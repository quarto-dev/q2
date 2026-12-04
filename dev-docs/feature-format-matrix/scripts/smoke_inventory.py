#!/usr/bin/env python3
"""Static inventory of q2 smoke-all documents: formats, predicate kinds, row mapping.

usage: smoke_inventory.py <smoke-all-dir> <out.json>
Rows come from config/mapping-rules-smoke.yml, then from mapping-smoke.llm.json
(committed LLM judgments). Documents with neither are listed under `unmapped`,
which is the work list for the LLM categorization step.
"""
import json, pathlib, re, sys, yaml
root, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
cfg = pathlib.Path(__file__).parent / "config"
rules = yaml.safe_load((cfg/"mapping-rules-smoke.yml").read_text())
llm_p = cfg/"mapping-smoke.llm.json"
llm = json.loads(llm_p.read_text()) if llm_p.exists() else {}
COL = {"html":"HTML","dashboard":"Dashboard","revealjs":"RevealJS","typst":"Typst","pdf":"PDF (LaTeX)",
       "latex":"PDF (LaTeX)","beamer":"Beamer","docx":"Docx","pptx":"Pptx","gfm":"GFM"}
def base(f): return re.split(r"[+-]", str(f))[0]
docs, unmapped = [], []
for p in sorted(root.rglob("*.qmd")):
    rel = p.relative_to(root).as_posix()
    text = p.read_text(errors="replace")
    m = re.match(r"^---\n(.*?)\n---", text, re.S)
    try: fm = yaml.safe_load(m.group(1)) if m else {}
    except Exception: fm = {}
    fm = fm or {}
    fmt = fm.get("format")
    declared = set([fmt] if isinstance(fmt, str) else (fmt or {}).keys() if isinstance(fmt, dict) else [])
    tests = (fm.get("_quarto") or {}).get("tests") or {}
    keys = {k for k in tests if k != "run"}
    run = tests.get("run") or {}
    cols = sorted({COL[base(k)] for k in declared | keys if base(k) in COL})
    preds = sorted({pk for k,v in tests.items() if isinstance(v, dict) and k != "run" for pk in v})
    row = next((r["row"] for r in rules if rel.startswith(r["prefix"])), None) or llm.get(rel)
    d = dict(path=rel, title=fm.get("title"), formats=cols, test_keys=sorted(keys), predicates=preds,
             skipped=bool(run.get("skip")), row=row)
    docs.append(d)
    if not row: unmapped.append(dict(path=rel, title=fm.get("title"), formats=cols, preds=preds, head=re.sub(r"\s+"," ",text[m.end() if m else 0:][:300])))
json.dump(dict(root=str(root), n=len(docs), docs=docs, unmapped=unmapped), out.open("w"), indent=1)
print(f"{len(docs)} docs; mapped={len(docs)-len(unmapped)} unmapped={len(unmapped)}")
