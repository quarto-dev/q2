"""Dump Quarto 1 feature-format matrix probes (front matter: formats, quality, comments, test keys) to JSON.

usage: dump_q1_matrix.py <out.json>   (reads ~/src/quarto-cli/dev-docs/feature-format-matrix/qmd-files)
"""
import sys, json, pathlib, yaml
root = pathlib.Path.home() / "src/quarto-cli/dev-docs/feature-format-matrix"
rows = []
for p in sorted(root.glob("qmd-files/**/*.qmd")):
    if "_files" in p.parts: continue
    lines = p.read_text().splitlines()
    idx = [i for i,l in enumerate(lines) if l.strip()=="---"]
    if len(idx) < 2: continue
    try: fm = yaml.safe_load("\n".join(lines[idx[0]+1:idx[1]]))
    except Exception as e: continue
    fmts = {}
    for k,v in (fm.get("format") or {}).items():
        v = v if isinstance(v, dict) else {}
        fmts[k] = {"quality": v.get("quality","unknown"), "comment": v.get("comment")}
    tests = list((fm.get("_quarto") or {}).get("tests", {}).keys())
    rows.append({"path": "/".join(p.relative_to(root/"qmd-files").parts), "title": fm.get("title"), "formats": fmts, "test_keys": tests})
json.dump(rows, open(sys.argv[1],"w"), indent=1)
print(len(rows))
