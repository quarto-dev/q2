#!/usr/bin/env python3
"""Give each top-level row explicit `cells` for the non-TeX formats, from the scripted evidence.

usage: pin_scripted_top_level.py   (needs evidence/probe-render.json and evidence/smoke-inventory.json)

Rule (the dry-run rule): D = at least one non-skipped smoke doc for the row+format and no failing
probe; P = not D but a probe renders or a smoke doc exists; N otherwise. `pdf` and `beamer` are
left to roll up from their children (apply_latex_status.py). A stopgap until the hierarchy pass
lets an LLM judge parent cells; it keeps the non-TeX columns comparable with the first dry run.
"""
import json, pathlib, yaml

proj = pathlib.Path(__file__).resolve().parent.parent
cfg = proj / "scripts/config"
feat = json.loads((proj / "features.json").read_text())
prules = yaml.safe_load((cfg / "mapping-rules.yml").read_text())
srules = yaml.safe_load((cfg / "mapping-rules-smoke.yml").read_text())
probe = json.loads((proj / "evidence/probe-render.json").read_text())
smoke = json.loads((proj / "evidence/smoke-inventory.json").read_text())
FID = {"HTML": "html", "Dashboard": "dashboard", "RevealJS": "revealjs", "Typst": "typst", "Docx": "docx",
       "Pptx": "pptx", "GFM": "gfm"}


def prow(p):
    return next((r["row"] for r in prules if p.startswith(r["prefix"])), None)


for r in feat["features"]:
    if any(c.get("basis") == "human" for c in r.get("cells", {}).values()):
        continue  # a row set by a person (Manuscript projects, planned for 2.1) keeps its cells
    cells = {}
    for col, fid in FID.items():
        if fid in r.get("na", []):
            continue
        pr = [x for x in probe["results"] if prow(x["probe"]) == r["id"] and x["col"] == col]
        sm = [d for d in smoke["docs"] if d["row"] == r["id"] and col in d["formats"] and not d["skipped"]]
        ok = sum(x["status"] == "ok" for x in pr)
        lvl = "D" if sm and ok == len(pr) else "P" if (ok or sm) else "N"
        cells[fid] = {"level": lvl, "basis": "scripted", "note": f"{ok}/{len(pr)} probes render, {len(sm)} smoke docs (row-level rule)"}
    r["cells"] = cells
(proj / "features.json").write_text(json.dumps(feat, indent=1, ensure_ascii=False) + "\n")
print("pinned top-level cells for", len(feat["features"]), "rows")
