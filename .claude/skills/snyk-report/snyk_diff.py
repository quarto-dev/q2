#!/usr/bin/env python3
"""Reproduce a Snyk PR check locally: scan PR head and base with the Snyk CLI,
diff the issues, enrich each new issue from the public security.snyk.io page,
and write a Markdown report. See SKILL.md. Run from the repo root."""
import argparse, html, json, re, subprocess, sys, urllib.request
from pathlib import Path


def sh(*cmd, cwd=None, check=True):
    return subprocess.run(cmd, cwd=cwd, check=check, capture_output=True, text=True)


def scan(wt: Path):
    """Run `snyk test --all-projects` in wt; return {(id, pkg, version): info}."""
    r = sh("snyk", "test", "--all-projects", "--json",
           "--exclude=node_modules,target,.worktrees", cwd=wt, check=False)
    if r.returncode not in (0, 1):  # 1 = vulns found; anything else is a real failure
        sys.exit(f"snyk failed in {wt} (exit {r.returncode}):\n{r.stdout[:500]}\n{r.stderr[:500]}")
    data = json.loads(r.stdout)
    data = data if isinstance(data, list) else [data]
    # The CLI reports unscannable projects on stderr as "<manifest>:\n  <reason>".
    skipped = re.findall(r"^(\S+):\s*\n\s+(.+)$", r.stderr, flags=re.M)
    out, ecosystems = {}, {}
    for p in data:
        ecosystems[p.get("packageManager", "?")] = ecosystems.get(p.get("packageManager", "?"), 0) + 1
        for v in p.get("vulnerabilities", []):
            out[(v["id"], v["packageName"], v["version"])] = dict(
                severity=v["severity"], title=v["title"], manifest=p.get("displayTargetFile"),
                path=" › ".join(v.get("from", [])[1:]), fixed_in=v.get("fixedIn") or [])
    return out, ecosystems, skipped


def vuln_page(vid):
    """Public (no login) details: overview text and Snyk CVSS."""
    try:
        t = urllib.request.urlopen(f"https://security.snyk.io/vuln/{vid}", timeout=30).read().decode("utf-8", "ignore")
    except Exception as e:
        return {"error": str(e)}
    t = re.sub(r"<(script|style)[^>]*>.*?</\1>", "", t, flags=re.S)
    t = html.unescape(re.sub(r"\s+", " ", re.sub(r"<[^>]+>", " ", t)))
    ov = re.search(r"Overview (.*?) (?:Remediation|References)", t)
    cvss = re.search(r"Snyk Recommended ([\d.]+) (\w+)", t)
    cve = re.search(r"\b(CVE-\d{4}-\d+)\b", t)
    return {"overview": ov.group(1) if ov else None, "cvss": f"{cvss.group(1)} {cvss.group(2)}" if cvss else None,
            "cve": cve.group(1) if cve else None}


def preflight():
    """Fail early: a missing tool makes Snyk silently skip a whole ecosystem."""
    import shutil
    for tool, why in (("snyk", "brew install snyk-cli, then `snyk auth`"), ("gh", "GitHub CLI"),
                      ("uv", "brew install uv; without it Snyk skips uv.lock (Python deps)")):
        if not shutil.which(tool):
            sys.exit(f"missing `{tool}`: {why}")
    if sh("snyk", "config", "get", "api", check=False).stdout.strip() == "" and \
            sh("snyk", "whoami", "--experimental", check=False).returncode != 0:
        sys.exit("snyk is not authenticated: run `snyk auth` (SSO browser flow)")


def main():
    preflight()
    ap = argparse.ArgumentParser()
    ap.add_argument("pr", type=int)
    ap.add_argument("--repo", default="quarto-dev/q2")
    ap.add_argument("--keep", action="store_true", help="keep the scan worktrees")
    a = ap.parse_args()

    pr = json.loads(sh("gh", "pr", "view", str(a.pr), "--repo", a.repo, "--json",
                       "title,headRefName,baseRefName,headRefOid").stdout)
    sh("git", "fetch", "origin", pr["headRefName"], pr["baseRefName"])
    wts = {}
    for role, ref in (("head", pr["headRefOid"]), ("base", f"origin/{pr['baseRefName']}")):
        wt = Path(".worktrees") / f"snyk-{a.pr}-{role}"
        if not wt.exists():
            sh("git", "worktree", "add", "--detach", str(wt), ref)
        wts[role] = wt
    try:
        head, eco, skipped = scan(wts["head"])
        base, _, _ = scan(wts["base"])
    finally:
        if not a.keep:
            for wt in wts.values():
                sh("git", "worktree", "remove", "--force", str(wt), check=False)

    new = {k: v for k, v in head.items() if k not in base}
    gone = {k: v for k, v in base.items() if k not in head}
    lines = [f"# Snyk report for PR #{a.pr}: {pr['title']}", "",
             f"Head `{pr['headRefOid'][:9]}` vs base `{pr['baseRefName']}`, scanned locally with the Snyk CLI "
             f"({', '.join(f'{n} {k}' for k, n in sorted(eco.items()))} projects).", "",
             f"**{len(new)} new issue(s)** introduced by this PR; {len(gone)} resolved; "
             f"{len(head) - len(new)} pre-existing on both sides.", ""]
    for (vid, pkg, ver), v in sorted(new.items(), key=lambda kv: kv[1]["severity"]):
        d = vuln_page(vid)
        lines += [f"## {v['title']} in `{pkg}@{ver}` ({v['severity']})", "",
                  f"- Issue: [{vid}](https://security.snyk.io/vuln/{vid})" + (f" ({d['cve']})" if d.get("cve") else ""),
                  f"- Snyk CVSS: {d.get('cvss') or 'unknown'}",
                  f"- Manifest: `{v['manifest']}`", f"- Introduced through: `{v['path']}`",
                  f"- Fixed in: {', '.join(v['fixed_in']) or 'no fixed version'}", "",
                  d.get("overview") or f"(overview unavailable: {d.get('error')})", ""]
    lines += ["## Coverage notes", "",
              "- Rust/Cargo is not covered, and Snyk's platform doesn't scan it either "
              "(no `snyk test`/SCM import for Cargo; see docs.snyk.io supported-languages/rust).",
              *[f"- CLI could not scan `{m}`: {why}. The platform may still scan it." for m, why in skipped],
              "- This is a local reproduction, not the Snyk platform's own result; counts can differ.", ""]
    out = Path("claude-notes/snyk") / f"pr-{a.pr}.md"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(lines))
    print(f"wrote {out}: {len(new)} new, {len(gone)} resolved")


if __name__ == "__main__":
    main()
