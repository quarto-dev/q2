---
title: "QPR implementability review 12"
---

Review of the rewritten Quarto Pandoc Resources (QPR) epic and its child plans at HEAD `8497c4b65`. Two reviewers worked in parallel:
Reviewer A took the day-one operator plans and Reviewer B took the seam and test plans. Their raw reports are scratch files and are not
committed. This note keeps only the findings that I re-checked against the plan text.

## Verdict

A worker can still execute the plans. No finding stops a worker outright. The rewrite left one real defect class, which is
**leftover cross-plan seams**: places where plan X still describes plan Y's work the way the old text did (the identity test, the
Q1-side dumper, golden regeneration by plan 05, the 07a-0 start condition). Beyond those, the main gaps are four unnamed pieces of state:
a recorded-values home, a first-class place for permission-row evidence, a definition of `expected-diffs.toml` absence behavior, and a
fixture path for the row 11 allow-list entry. The rest are wording ambiguities. Reviewer findings that I could not confirm, or that the
text refutes, are listed separately below.

## Confirmed findings

I re-read the cited text for each row. "Rev" gives the reviewer's own number (A for Reviewer A, B-Fn for Reviewer B).

| # | Severity | Location | Finding | Proposed fix | Decision |
|---|---|---|---|---|---|
| 1 | misleads | `03a-seam-shared-repo.md:423` against `05-bundle-splitting.md:238` | 03a says "The repo-CI identity test is landed by plan 05". 05 says "the CI identity job and `identity.sh` are plan 01c's". 01c owns the job. | Rewrite 03a:423 to say plan 01c lands the job and 05 lands only the luaunit dump-hook test. State how 05 runs its own "Identity" test before 01c closes, or drop that test from 05. (B-F1) | 67 |
| 2 | misleads | `05-bundle-splitting.md:151`, `:186` against `01c-identity-job.md:42` | 05 credits 01c with the Q1-side dumper. 01c says plan 07a0 writes `scripts/q1-dump-default-list`. | Replace "Plan 01c's Q1-side dumper" with "plan 07a0's `scripts/q1-dump-default-list`". (B-F2) | 67 |
| 3 | misleads | `01c-identity-job.md:34` against the epic phases table | 01c says 07a-0 "cannot start until the rest of plan 01 is done". The epic starts 07a-0 after 01a only, and lists 01c as starting after 01b and 07a-0. | Reword 01c:34 to "07a-0 starts after 01a and finishes before 01c". Also state in 01b that its rollback rehearsal needs 07a-0's scripts, so 01b closes after 07a-0 starts. (A) | 67 |
| 4 | misleads | `08a-upstream-fixes.md:133` against the epic artifacts table | 08a says the golden "regenerates in plans 05, 03b and 08a to 08c". Plan 05 changes only the repo and makes no q2 commit. The artifacts table says 03b, then 08a, 08b and 08c. | Remove "05" from 08a:133. (B-F18) | 82, 83 |
| 5 | misleads | `08b-seam-consumers.md` row 9 | Step (i) pulls the carry tip, which moves `share_tree_version`. Only step (ii) regenerates the golden, so the golden is stale between the steps. | Regenerate the golden in the same commit as the pull in step (i). (B-F21) | 83 |
| 6 | misleads | `08a-upstream-fixes.md:158` | The row 11 allow-list entry names neither a fixture path nor an output glob. The artifact format needs `<fixture-path>`, a tab, `<output-file-or-glob>`. | Name the margin-citation Typst fixture path and its `.typ` output. (B-F19) | 130 |
| 7 | misleads | `08b-seam-consumers.md:109` | The ledger rows for rows 5 and 9 give no verdict, side or evidence value, though 03b's schema requires them. | Add the literal values (verdict, `side`, `reach`, `evidence`) to the item. (B-F20) | 94 |
| 8 | misleads | `08c-q2-rust-rows.md:131` | "the pinned tag". Q1's head carries no tag, and the pin is a 40-character sha (epic Pins file row). | Write "the pinned commit". (B-F22) | 73 |
| 9 | misleads | `06a-census.md:82`, `:147` against `03b-seam-q2-side.md:142-143` | 06a says the `reach` and `side` columns are added later. 03b already defines both, nullable at bootstrap. | Reword 06a to "fills" the columns 03b defines. (B-F7) | 126 |
| 10 | misleads | `06a-census.md:9` and `06b-leave-one-out.md` headers against the epic phases table | The headers say "q2 only". The epic table says "q2, repo (throwaway)", and the census probe edits the repo's bundle builder. | Make the headers match the epic table. (B-F8) | 94 |
| 11 | misleads | `06b-leave-one-out.md:18`, `:69`, `:256` against `03b-seam-q2-side.md:139` | `baseline_share_tree_id` can mean either of plan 00's two values: the 64-hex `share_tree_version` or the 16-hex recording id. | Name the one value (BASELINE-RECORDING-ID or BASELINE-SHARE-VERSION) in the 03b schema row and use that name in 06b. (B-F6) | 61 |
| 12 | misleads | `02a-q2-consumes-repo.md:191-192` against decision 122 | 02a says `re-add` runs "at the recorded split, or at `--from … --ref …` when given". Decision 122 says "`re-add` takes `--from` and `--ref`" and "There is no default `--from`". A worker cannot tell whether bare `re-add` is legal. | Rule on bare `re-add` (see ruling R3), then make the two texts agree. (A) | 122 |
| 13 | misleads | `01a`, `09` gate rows 1 and 3a | 01a's header records "the repo tip SHA"; 09 reads SEED-TIP. 01a:309 does define SEED-TIP and MAIN-TIP, so the gap is only the header wording. | Use SEED-TIP and MAIN-TIP in 01a's "Done when". (A) | 61 |
| 14 | misleads | `00`, `01a`, `02b` against the epic artifacts table | No plan contains a `## Recorded values` heading, because the plans are specifications; each says a worker creates it. Plan 02a's byte-identity digests and the evidence for permission rows 1, 3a, 3, 4 and 5 have no named home. | Add a one-line template of the section to plan 00 and name a home for the evidence of each permission row in 09. (A) | 61 |
| 15 | misleads | `09-gates-and-first-push.md:43`, `:88`, `:73` | The `gh run list` calls pass no `-R` or default-repo setting, although the clone has two remotes (`origin`, `staging`). Without `-R` the command reads the wrong repo. | Add `-R <owner>/<repo>` to each call, or add a `gh repo set-default` step to 01a. (A) | 71 |
| 16 | misleads | `09-gates-and-first-push.md` rows 1 and 3a | Row 1 pushes the `q1/base` tag, but 01a's push command omits it. Row 1's "must equal the seeded tip" disagrees with its evidence, which compares with `HEAD`. | Align the tag push and the comparison target (SEED-TIP). (A) | 79 |
| 17 | misleads | `10-final-assembly.md`, "Resuming after a pause" | The procedure does not cover a stop in the middle of step 2, because `NEW` is computed only after the re-add. It also gives no force-push command and no state-discovery commands. | Add state-discovery commands (`git status`, `git log`, `git ls-remote`) and the exact force-push refspec. (A) | 79 |
| 18 | misleads | `03a`, decision 52 | 03a describes the Typst-partial check but has no test or checklist item. The declared-Q1-changes list that would exempt `editorial-marks.typ` has no file. "Allow-list" means two things (decisions 11 and 52 against 130), and `07a1-q1-proof-of-concept.md:166` uses the wrong one. | Add a checklist item and a named file for the exemption list. Rename one of the two allow-lists. (B-F10) | 52, 130 |
| 19 | misleads | `03b-seam-q2-side.md` against the pull that supplies the dump hook | 03b writes its classification tests before the pull that supplies the dump hook, so they first fail for the wrong reason. | Order the pull first, or write the tests against a stub dump. (B-F13) | 83 |
| 20 | misleads | `03a-seam-shared-repo.md:418` | "Run the spike items first" names no command and no order. | List the spike items with commands, or remove the line. (B-F12) | none |
| 21 | misleads | `04a-replay-mode.md:255` | The driver reads `expected-diffs.toml` "beside the recordings", but the plan does not say what the driver does when the file is absent. | State that an absent file means an empty list. (B-F16, partly) | 142 |
| 22 | misleads | `00-absorb-q1-head.md` | The plan says to "choose" the base commit, although the epic fixes it at `cda410214`. The prototype-copy instruction names whole scratch trees (one holds about 15,000 `.qmd` files), not files. The eleven twin fixtures appear in none of them. | Name `cda410214` and list the files to copy. (A) | none |
| 23 | misleads | all plans | No plan creates a `.gitignore` for the new repo, although decision 93 puts worktrees under `.worktrees/` and `import-from-q1` caches a clone in `.cache/q1`. | Add a `.gitignore` to 01a's seeded files. (A) | 93 |
| 24 | cosmetic | `05-bundle-splitting.md:160` | "seven bundles" against the table that follows, which lists more members and composites than seven. I did not count the bundles independently. | Count once, state the number, and tie it to 03b's "133 names, 75 entries" (B-F3 to F5). | none |
| 25 | cosmetic | A, question 6 | Unix-only commands without a platform note, including the macOS-specific path list in the leak grep in 07a0. | Add a one-line "Unix shell" note to the epic's "Gates" section. (A) | none |

## Rejected findings

| Finding | Why rejected |
|---|---|
| B: 03a:168 cites decision 56 without stating the rule | Decision 56 says `register` receives a facade exposing only `add_entry` and `add_segment`. That states why a profile cannot reach `registry.specs`. |
| B: 03b:235 cites decision 35 without stating the rule | Decision 35 fixes the segment order (`init`, `shim`, `normalize`, …) with markers at fixed boundaries. That states why the shim sits between `init` and `normalize`. |
| A: "`SEED-TIP` is not recorded anywhere" | 01a:309 records SEED-TIP and MAIN-TIP. Only the header wording differs (row 13). |
| A and B: line-number claims about Q1 "verified" | Reviewer B confirmed the cited lines for `prepare-dist.ts`, `filters.ts`, `format-pdf.ts`, `format-typst.ts`, `book-numbering.lua` and the `main.lua` marker pair at `cda410214`. The remaining gap (no recheck command) is cosmetic and appears as ruling R2. |

## Rulings needed

1. **R1: recorded-values home (row 14).** Should plan 00 own a template for `## Recorded values`, or should the epic carry one
   shared "Evidence ledger" section that every plan appends to?
2. **R2: Q1 recheck commands.** Should each plan that cites a Q1 line number or count carry a one-line `git -C <q1> show
   cda410214:<path>` recheck, or should one epic paragraph state the recheck rule for all plans?
3. **R3: bare `re-add` (row 12).** Is `re-add` with neither `--from` nor `--ref` legal (it re-adds at the recorded split), or does
   decision 122 require both? 02a's text and decision 122 give different answers.
4. **R4: two allow-lists (row 18).** Which name does the Typst-partial exemption list keep, and which name does the differential
   allow-list of decision 130 keep?
5. **R5: bundle count (row 24).** Is "seven bundles" or the table's longer list correct? I did not count independently.

## Resolution

The rulings R1 to R5 were decided as recommended, and the plans were rewritten in place (no appended notes) in the same commit
as this report:

- **R1:** each plan keeps a `## Recorded values` table (Name, Value, Command, SHA); plan 00 holds a pre-built one, the epic\'s
  "Cross-plan artifacts" section states the template, and `09-evidence/permissions.md` holds the evidence for permission rows 1 to 5.
- **R2:** one epic paragraph, "Rechecking a Q1 fact".
- **R3:** bare `re-add` is legal and re-adds the recorded split; `--ref` without `--from` is an error (decision 122 and plan 02a).
- **R4:** the Typst-partial list is the declared-Q1-changes list, a separate file from the differential allow-list; plan 01b gained
  the check\'s test and decision 52\'s wording changed.
- **R5:** the count is nine (plan 05).

All 25 table rows are fixed. The eight reviewer findings that the table did not carry (B-F9, B-F11, B-F14, B-F15, B-F17, B-F23,
B-F24 and B-F25) were then checked against the text, confirmed and fixed in a second commit. B-F14 resolved without a ruling:
revealjs, HTML and dashboard are native in q2 (`PandocTarget::for_identifier` returns `None`), so the classification test has no
input for them and the Q1 differential alone covers them.

A third pass reviewed the first fix commit as a worker would and found 14 defects, all fixed in a third commit. The main one: the
Typst-partial check would have gone red when plan 08c added `editorial-marks.typ`, because no exemption file existed. The
declared-Q1-changes list is now the file `scripts/ci/q1-declared-partials.txt` (plan 01b creates it empty, plan 08c row 14 lists the
partial), and decisions 11, 52, 85 and 151 match the plans.

## Recommendation

- **Fix as plan rewrites (no ruling needed):** rows 1 to 11, 13, 15 to 17, 19 to 23.
- **Need a ruling first:** rows 12 and 18, and the recorded-values design in row 14 (R1 to R4).
- **Cosmetic:** rows 24 and 25.
