#!/usr/bin/env python3
"""Turn a verbose smoke-all run log into review/<area>/docs.json (per-document status + manifest data).

usage: parse_smoke_run.py <run-log> <smoke-all-dir> <manifest-subdirs,comma-separated> <out-dir>
example: parse_smoke_run.py tex-run.log crates/quarto/tests/smoke-all q1,new review/tex   (run inside the repo root)

The log comes from:  SMOKE_FILTER=tex/ cargo nextest run -p quarto -E 'binary(integration) & test(smoke_all::)' --no-capture
The harness prints one line per document: a check mark (pass), `~` (expected failure, with its
reason), a circled slash (skipped, with its reason) or a cross (failure). Writes docs.json and
run-results.txt (the filtered log lines).
"""
import collections, json, pathlib, re, sys, tomllib

log, smoke, subdirs, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), sys.argv[3].split(","), pathlib.Path(sys.argv[4])
area = out.name  # e.g. "tex": manifests live under smoke-all/<area>/<subdir>/manifest.toml
man = {}
for sd in subdirs:
    mp = smoke / area / sd / "manifest.toml"
    if mp.exists():
        for e in tomllib.loads(mp.read_text()).get("fixture", []):
            man[f"{area}/{sd}/{e['path']}"] = e
res, lines = {}, []
for l in log.read_text().splitlines():
    m = re.match(r"\s+(✓|~|⊘|✗) (\S+)(?: \[(\w+)\] expected failure: (.*)| \(skipped: (.*)\))?", l)
    if not m:
        if l.startswith("Results:"):
            lines.append(l)
        continue
    lines.append(l)
    sym, p, key, why, skip = m.groups()
    r = res.setdefault(p, {"status": {"✓": "pass", "~": "expected-fail", "⊘": "skipped", "✗": "FAIL"}[sym],
                           "expected_failures": [], "skip": skip})
    if why:
        r["expected_failures"].append({"spec": key, "reason": why})
rows = []
for p, r in sorted(res.items()):
    m = man.get(p, {})
    rows.append(dict(path=p, feature=m.get("feature"), plan=m.get("plan"), gates=m.get("gates"), difference=m.get("difference"), **r))
out.mkdir(parents=True, exist_ok=True)
(out / "docs.json").write_text(json.dumps(rows, indent=1, ensure_ascii=False) + "\n")
(out / "run-results.txt").write_text("\n".join(lines) + "\n")
print(len(rows), dict(collections.Counter(r["status"] for r in rows)))
