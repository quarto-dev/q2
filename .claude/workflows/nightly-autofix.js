export const meta = {
  name: 'nightly-autofix',
  description: 'Gate open q2 issues for unattended fixing, open PRs for the ones that pass, and repair red autofix PRs',
  whenToUse: 'Run via /nightly-issue-sweep, usually unattended overnight. args: {root, date, maxFixes?, dryRun?, issues?, gateLimit?, trustedUsers?, maxAttempts?, softFloorGb?, hardFloorGb?, maxTargetGb?}',
  phases: [
    { title: 'Housekeeping', detail: 'reset .worktrees/autofix, prune merged branches, cargo clean when disk is low' },
    { title: 'Repair', detail: 'one fix attempt per red or conflicting autofix PR' },
    { title: 'Select', detail: 'deterministic pre-filter of open issues' },
    { title: 'Gate', detail: 'gate-only verdict per candidate; comments on intrinsic failures' },
    { title: 'Fix', detail: 'sequential sweep-mode fixes, no CI watching' },
  ],
}

// Keep in sync with "Gate version" in autonomously-fix-small-issue/SKILL.md.
const GATE_VERSION = 1
// The sweep runs as this GitHub account, which has no role on quarto-dev/q2: it pushes
// to its own fork and opens fork PRs, whose CI waits for a maintainer's approval.
// Housekeeping aborts the run when gh is logged in as anyone else. The scripts take it
// as --bot; this is the one place it is set.
const BOT = 'cscheid-autofix-bot'

// Maintainers whose hand-written issue comments are binding decisions for the gate, fix and
// repair agents (select_candidates.py --decider). Deliberately not an argument: trusting a
// user for one run (trustedUsers) lets their text in, but doesn't let them decide.
const DECIDERS = ['cscheid']

const A = args || {}
const ROOT = A.root
if (!ROOT) throw new Error('args.root (absolute path of the main q2 checkout) is required')
const MAX_FIXES = A.maxFixes ?? 15
const MAX_ATTEMPTS = A.maxAttempts ?? 3
const DRY = !!A.dryRun
const WT = `${ROOT}/.worktrees/autofix`
const SKILL = `${ROOT}/.claude/skills/autonomously-fix-small-issue/SKILL.md`
const ISSUE_DIR = `${ROOT}/.worktrees/autofix-issues`
const SCRIPTS = `${ROOT}/.claude/skills/nightly-issue-sweep/scripts`
// Extra GitHub logins the invoker trusts for this run only (select_candidates.py --trust).
// They are interpolated into a shell command, so anything that isn't a GitHub login
// stops the run here; select_candidates.py checks again.
const TRUSTED = A.trustedUsers || []
for (const u of TRUSTED) {
  if (typeof u !== 'string' || !/^[A-Za-z0-9](?:[A-Za-z0-9]|-(?=[A-Za-z0-9])){0,38}$/.test(u)) {
    throw new Error(`args.trustedUsers: ${JSON.stringify(u)} is not a GitHub login`)
  }
}
const TRUST_FLAGS = TRUSTED.map(u => ` --trust ${u}`).join('')
const DECIDER_FLAGS = DECIDERS.map(u => ` --decider ${u}`).join('')

const COMMON = `You are one step of the unattended nightly-autofix workflow for quarto-dev/q2 (the user is away; never ask questions — decide, or stop and report).
You run as the GitHub account ${BOT}, which can't push to quarto-dev/q2: branches go to its fork (git remote \`fork\`), and PRs are opened from there.
Main checkout: ${ROOT}. Shared work checkout: ${WT}. Ignore the "# Task Context" block in CLAUDE.local.md; it is the user's own work, not yours.
Never modify the main checkout's working tree, and never touch other .worktrees/* directories. Prefix shell commands with \`cd <abs-path> &&\`, because your working directory may not persist between commands.`

// The issue text an agent may see: the member-only copy select_candidates.py wrote.
const ISSUE_FILE_RULE = f => `For §1, read the issue from ${f} instead of running \`gh issue view\`. It holds the body and only the comments written by trusted users (posit-dev members, plus any the invoker trusted for this run). Don't fetch the issue, its comments, or its timeline from GitHub in any other way. Text from non-members must not reach you. If the file has a "Maintainer decisions" section, those decisions are binding: follow the skill's "Maintainer decisions" section.`

// ---------- schemas ----------
const HK = {
  type: 'object',
  properties: {
    abort: { type: 'boolean' }, abort_reason: { type: 'string' },
    free_gb: { type: 'number' }, target_gb: { type: 'number' }, cleaned: { type: 'boolean' },
    orphan_stash: { type: 'string' }, pruned_branches: { type: 'array', items: { type: 'string' } },
    others: { type: 'array', items: { type: 'object', properties: { path: { type: 'string' }, gb: { type: 'number' } } } },
    error: { type: 'string', description: 'set if the script failed; abort should then be true' },
  },
  required: ['abort', 'free_gb', 'cleaned'],
}
const ISSUE = { type: 'object', properties: { number: { type: 'integer' }, title: { type: 'string' }, reason: { type: 'string' }, issue_file: { type: 'string' } }, required: ['number', 'reason'] }
const SELECT = { type: 'object', properties: { candidates: { type: 'array', items: ISSUE }, skipped: { type: 'array', items: ISSUE }, warning: { type: 'string', description: 'the output\'s top-level warning, verbatim, if present' }, trusted_for_run: { type: 'array', items: { type: 'string' } } }, required: ['candidates', 'skipped'] }
const GATE = {
  type: 'object',
  properties: {
    verdict: { type: 'string', enum: ['pass', 'fail-intrinsic', 'fail-environment'] },
    failed_checks: { type: 'array', items: { type: 'string' } },
    summary: { type: 'string', description: 'one or two sentences: what the fix would be (pass) or why it failed' },
    estimated_files: { type: 'integer' },
    comment_posted: { type: 'boolean' },
    comment_text: { type: 'string', description: 'the comment body you posted, or would have posted in dry-run' },
  },
  required: ['verdict', 'summary', 'comment_posted'],
}
const FIX = {
  type: 'object',
  properties: {
    status: { type: 'string', enum: ['pr_opened', 'gate_failed', 'stopped'] },
    pr_url: { type: 'string' }, strand: { type: 'string' }, branch: { type: 'string' },
    summary: { type: 'string', description: 'behaviour change, or why you stopped' },
    local_checks: { type: 'string', description: 'checks run locally and their results' },
  },
  required: ['status', 'summary'],
}
const PRLIST = { type: 'array', items: { type: 'object', properties: { number: { type: 'integer' }, title: { type: 'string' }, head: { type: 'string' }, state: { type: 'string' }, attempts: { type: 'integer' }, ignore_failures: { type: 'array', items: { type: 'string' } }, rerun: { type: 'array', items: { type: 'string' } } } } }
const SHARED = { type: 'array', items: { type: 'object', properties: {
  key: { type: 'string' }, kind: { type: 'string' }, prs: { type: 'array', items: { type: 'integer' } },
  autofix_prs: { type: 'array', items: { type: 'integer' } }, untouched_prs: { type: 'array', items: { type: 'integer' } },
  on_main: { type: 'boolean' } }, required: ['key', 'prs', 'on_main'] } }
const PRS = {
  type: 'object',
  properties: { needs_repair: PRLIST, blocked_shared: PRLIST, awaiting_rerun: PRLIST, awaiting_approval: PRLIST, pending: PRLIST, green: PRLIST, needs_human: PRLIST,
    shared_failures: SHARED, ci_notes: { type: 'array', items: { type: 'string' } } },
  required: ['needs_repair', 'blocked_shared', 'awaiting_rerun', 'awaiting_approval', 'pending', 'green', 'needs_human', 'shared_failures'],
}
const STRANDS = { type: 'object', properties: { strands: { type: 'array', items: { type: 'object', properties: {
  key: { type: 'string' }, strand: { type: 'string' }, action: { type: 'string', enum: ['created', 'commented', 'failed'] } },
  required: ['key', 'action'] } } }, required: ['strands'] }
const REPAIR = {
  type: 'object',
  properties: {
    outcome: { type: 'string', enum: ['pushed_fix', 'merged_main', 'flaky_rerun_requested', 'no_change', 'needs_human'] },
    summary: { type: 'string' },
  },
  required: ['outcome', 'summary'],
}

// ---------- steps ----------
const report = { gateVersion: GATE_VERSION, dryRun: DRY, sharedFailures: [], housekeeping: [], repairs: [], gates: [], fixes: [], skipped: [], notes: [] }
// Latest shared-failure analysis, keyed by failure key (later passes overwrite earlier ones).
const shared = new Map()
let hkCount = 0

async function housekeeping(reportOthers) {
  hkCount++
  const r = await agent(`${COMMON}
Run exactly this and return its JSON output as structured data (copy the fields; do not interpret):
  cd ${ROOT} && ${SCRIPTS}/housekeeping.sh --bot ${BOT}${reportOthers ? ' --report-others' : ''}${A.softFloorGb ? ` --soft-floor-gb ${A.softFloorGb}` : ''}${A.hardFloorGb ? ` --hard-floor-gb ${A.hardFloorGb}` : ''}${A.maxTargetGb ? ` --max-target-gb ${A.maxTargetGb}` : ''}
It can take several minutes when it runs cargo clean (use a long timeout). If it exits non-zero, set abort=true and put the stderr tail in "error".`,
    { label: `housekeeping #${hkCount}`, phase: 'Housekeeping', schema: HK, effort: 'low' })
  const hk = r || { abort: true, abort_reason: 'housekeeping agent died', free_gb: -1, cleaned: false }
  report.housekeeping.push(hk)
  if (hk.cleaned) log(`cargo clean ran; ${hk.free_gb} GB free`)
  if (hk.orphan_stash) log(`stashed orphaned changes: ${hk.orphan_stash}`)
  return hk
}

async function prStatus(label) {
  const st = await agent(`${COMMON}
Run exactly this and return its JSON output as structured data, unchanged (it reads CI logs when a PR is red, so allow several minutes):
  cd ${ROOT} && python3 -I -B ${SCRIPTS}/pr_status.py --bot ${BOT} --max-attempts ${MAX_ATTEMPTS} --shared`,
    { label, phase: 'Repair', schema: PRS, effort: 'low' })
  for (const f of (st && st.shared_failures) || []) shared.set(f.key, f)
  if (st && st.awaiting_approval && st.awaiting_approval.length) log(`CI awaiting maintainer approval: ${st.awaiting_approval.map(p => '#' + p.number).join(', ')}`)
  if (st && st.awaiting_rerun && st.awaiting_rerun.length) log(`waiting for a CI rerun (not repaired again): ${st.awaiting_rerun.map(p => '#' + p.number).join(', ')}`)
  if (st && st.blocked_shared.length) log(`blocked by shared failures (not repaired): ${st.blocked_shared.map(p => '#' + p.number).join(', ')}`)
  return st
}

// One braid strand per shared failure: comment on an existing one, else create it.
async function fileSharedStrands() {
  if (!shared.size) return
  const list = [...shared.values()].map(f => `- \`${f.key}\`: PRs ${f.prs.map(n => '#' + n).join(', ') || '(none)'}${f.on_main ? '; also fails on main' : ''}`).join('\n')
  const r = await agent(`${COMMON}
These CI failures were found on several unrelated PRs and/or on main tonight (${A.date || 'date unknown'}), so they are most likely a broken or flaky test, not the PRs' fault:
${list}
For each one: search braid for a non-closed strand about that test. Search for the last path segment of the test name (e.g. \`braid search marimo_place_of_record\`); for job/step keys, search the step name. Also check \`gh issue list --repo quarto-dev/q2 --search "<test name>"\` and mention any matching GitHub issue.
- If a strand exists: \`braid comment <id> "Shared CI failure on <date>: PRs ..., main: yes/no"\`.
- Otherwise: \`braid create "CI: shared failure in <short test name>" -t bug -p 1 -l testing -d "<key>. Failed on PRs ... (unrelated changes)<, and on main>. Found by the nightly autofix sweep; see the sweep report for <date>."\`
Do not try to fix the tests.`,
    { label: 'shared-failure strands', phase: 'Repair', schema: STRANDS, effort: 'low' })
  const ids = new Map(((r && r.strands) || []).map(x => [x.key, x]))
  report.sharedFailures = [...shared.values()].map(f => ({ ...f, strand: ids.get(f.key)?.strand, strand_action: ids.get(f.key)?.action || 'failed' }))
}

// One attempt per PR that needs it. Returns false if housekeeping says stop.
async function repairPass(tag) {
  if (DRY) return true
  const st = await prStatus(`pr status (${tag})`)
  if (!st) { report.notes.push(`pr status failed (${tag})`); return true }
  for (const pr of st.needs_repair) {
    const hk = await housekeeping(false)
    if (hk.abort) return false
    const r = await agent(`${COMMON}
Mode: **repair**. Read ${SKILL} and follow its "Repair mode" section for PR #${pr.number} ("${pr.title}", head branch ${pr.head}, current state: ${pr.state}). Previous repair attempts: ${pr.attempts}, so this is attempt ${pr.attempts + 1} of ${MAX_ATTEMPTS}.
Work only in ${WT} (housekeeping just reset it to a detached origin/main). Make exactly one attempt, then return. Do not wait for CI. If the PR body quotes a maintainer decision, your fix must keep to it.${pr.ignore_failures && pr.ignore_failures.length ? `
These failures also break other, unrelated PRs and/or main, so they are not this PR's fault. Leave them alone (no fix, no rerun request) and fix only the rest: ${pr.ignore_failures.map(k => '`' + k + '`').join(', ')}` : ''}`,
      { label: `repair #${pr.number}`, phase: 'Repair', schema: REPAIR })
    report.repairs.push({ pr: pr.number, title: pr.title, attempt: pr.attempts + 1, ...(r || { outcome: 'needs_human', summary: 'repair agent died' }) })
  }
  return true
}

// ---------- run ----------
phase('Housekeeping')
let hk = await housekeeping(true)
if (hk.abort) {
  report.notes.push(`aborted at start: ${hk.abort_reason || hk.error}`)
  return report
}

phase('Repair')
let alive = await repairPass('start')

phase('Select')
const sel = await agent(`${COMMON}
Run exactly this and return its JSON output as structured data (candidates, skipped, and warning and trusted_for_run if present, unchanged, including each candidate's issue_file):
  cd ${ROOT} && python3 -I ${SCRIPTS}/select_candidates.py --gate-version ${GATE_VERSION} --bot ${BOT} --issue-dir ${ISSUE_DIR}${TRUST_FLAGS}${DECIDER_FLAGS}`,
  { label: 'select candidates', phase: 'Select', schema: SELECT, effort: 'low' })
if (!sel) { report.notes.push('candidate selection failed'); return report }
if (sel.warning) report.notes.push(`trust filter: ${sel.warning}`)
if (TRUSTED.length) report.notes.push(`trust filter: also trusted for this run: ${TRUSTED.join(', ')} (select reported: ${(sel.trusted_for_run || []).join(', ') || 'none'})`)
// Trust filter (select_candidates.py): only issues by posit-dev members get here, and
// agents read the member-only issue_file, never the live issue. Fail closed if it's missing.
let candidates = sel.candidates.filter(c => c.issue_file && c.issue_file.startsWith(`${ISSUE_DIR}/`))
if (candidates.length < sel.candidates.length) {
  report.notes.push(`dropped ${sel.candidates.length - candidates.length} candidates with no member-only issue file`)
}
if (A.issues && A.issues.length) {
  const want = new Set(A.issues)
  candidates = candidates.filter(c => want.has(c.number))
  const missing = A.issues.filter(n => !candidates.some(c => c.number === n))
  const skippedNums = new Set(sel.skipped.map(s => s.number))
  const inSkipped = missing.filter(n => skippedNums.has(n))
  const notListed = missing.filter(n => !skippedNums.has(n))
  if (inSkipped.length) report.notes.push(`requested but not eligible: ${inSkipped.map(n => '#' + n).join(', ')} (see skipped)`)
  if (notListed.length) report.notes.push(`requested but not an open issue (a PR, closed, or nonexistent): ${notListed.map(n => '#' + n).join(', ')}`)
}
if (A.gateLimit && candidates.length > A.gateLimit) {
  report.notes.push(`gateLimit ${A.gateLimit}: deferred ${candidates.length - A.gateLimit} candidates to a later run`)
  candidates = candidates.slice(0, A.gateLimit)
}
report.skipped = sel.skipped
log(`${candidates.length} candidates to gate, ${sel.skipped.length} skipped by pre-filter`)

phase('Gate')
// Gates are read-only (they read code in ${WT}, which nothing mutates in this
// phase), so they run in parallel. The barrier is deliberate: the fix phase picks
// the best maxFixes passes from the full set.
const gates = await parallel(candidates.map(c => () =>
  agent(`${COMMON}
Mode: **gate-only**${DRY ? ', dry-run (do NOT post any comment; return the text you would post)' : ''}. Read ${SKILL} and follow §1, §2, and "Recording a gate failure" for issue #${c.number} ("${c.title}").
${ISSUE_FILE_RULE(c.issue_file)}
Read code in ${WT} (a fresh origin/main), not in the main checkout. Ignore the "Clean start" check; the fix step handles it. Do not create strands, branches, or files.`,
    { label: `gate #${c.number}`, phase: 'Gate', schema: GATE })
    .then(g => ({ number: c.number, title: c.title, issue_file: c.issue_file, why_eligible: c.reason, ...(g || { verdict: 'fail-environment', summary: 'gate agent died', comment_posted: false }) }))))
report.gates = gates.filter(Boolean)
const passes = report.gates.filter(g => g.verdict === 'pass')
  .sort((a, b) => (a.estimated_files ?? 9) - (b.estimated_files ?? 9))  // smallest first
log(`gate: ${passes.length} pass, ${report.gates.filter(g => g.verdict === 'fail-intrinsic').length} intrinsic fail, ${report.gates.filter(g => g.verdict === 'fail-environment').length} environment fail`)

if (DRY) {
  report.notes.push('dry run: fix and repair phases skipped')
  return report
}

phase('Fix')
const toFix = passes.slice(0, MAX_FIXES)
if (passes.length > MAX_FIXES) {
  report.notes.push(`maxFixes ${MAX_FIXES}: ${passes.length - MAX_FIXES} passing issues left for a later run: ${passes.slice(MAX_FIXES).map(p => '#' + p.number).join(', ')}`)
}
for (const g of toFix) {
  if (!alive) break
  hk = await housekeeping(false)
  if (hk.abort) { alive = false; report.notes.push(`stopped before #${g.number}: ${hk.abort_reason || hk.error}`); break }
  const r = await agent(`${COMMON}
Mode: **sweep**. Read ${SKILL} and follow it for issue #${g.number} ("${g.title}"), in sweep mode: work in ${WT} (housekeeping just reset it to a detached, fresh origin/main), push to the bot's fork and open the PR from it (§6, sweep mode), and stop after the PR is open and the push is confirmed. Skip §7 (no CI watching).
${ISSUE_FILE_RULE(g.issue_file)}
A gate-only pass already approved this issue: "${g.summary}". Re-check the gate quickly against what you find in the code; if it now fails, record it per "Recording a gate failure" and return status=gate_failed.
Return status=stopped (with the reason) if you hit a §5 failure you caused and can't fix within scope.`,
    { label: `fix #${g.number}`, phase: 'Fix', schema: FIX })
  report.fixes.push({ number: g.number, title: g.title, ...(r || { status: 'stopped', summary: 'fix agent died' }) })
  // Earlier PRs may have finished CI while this fix ran.
  alive = await repairPass(`after #${g.number}`)
}

phase('Repair')
if (alive) await repairPass('end')
report.finalPrs = await prStatus('pr status (final)')
await fileSharedStrands()
return report
