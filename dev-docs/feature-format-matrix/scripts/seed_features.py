#!/usr/bin/env python3
"""One-time (re)seed of ../features.json from the mechanical evidence.

usage: seed_features.py            (run from anywhere; paths are relative to this file)

features.json is the source of truth that the page displays and that the LLM
maintains. This script only bootstraps it: top level = Andrew's 23 rows
(config/taxonomy.yml), children = evidence groups (first two path components of
each Quarto 1 probe or q2 smoke document), cell levels from the dry-run rule.
Do not rerun it over a features.json that has been edited by hand or by the LLM.
"""
import collections, json, pathlib, sys, yaml

here = pathlib.Path(__file__).resolve().parent
proj = here.parent
cfg = here / "config"
tax = yaml.safe_load((cfg / "taxonomy.yml").read_text())["rows"]
fmts = yaml.safe_load((cfg / "formats.yml").read_text())
prules = yaml.safe_load((cfg / "mapping-rules.yml").read_text())
probe = json.loads((proj / "evidence/probe-render.json").read_text())
smoke = json.loads((proj / "evidence/smoke-inventory.json").read_text())
base = json.loads((proj / "baseline-andrew-2026-11-10.json").read_text())
FID = {"HTML": "html", "Dashboard": "dashboard", "RevealJS": "revealjs", "Typst": "typst",
       "PDF (LaTeX)": "pdf", "Beamer": "beamer", "Docx": "docx", "Pptx": "pptx", "GFM": "gfm"}
BASE_COLS = [c.replace("PDF(LaTeX)", "PDF (LaTeX)") for c in base["formats"]]


def prow(path):
    return next((r["row"] for r in prules if path.startswith(r["prefix"])), None)


def group(path):
    parts = path.split("/")[:-1] or ["(root)"]
    return "/".join(parts[:2])


def level(pr, sm):
    ok = sum(x["status"] == "ok" for x in pr)
    if sm and ok == len(pr):
        return "D"
    return "P" if (ok or sm) else "N"


def cell(pr, sm):
    ok = sum(x["status"] == "ok" for x in pr)
    return {"level": level(pr, sm), "basis": "scripted",
            "note": f"{ok}/{len(pr)} probes render, {len(sm)} smoke docs"}


features = []
for r in tax:
    na = [FID[c] for c in r.get("na", [])]
    prs = [x for x in probe["results"] if prow(x["probe"]) == r["id"]]
    sms = [d for d in smoke["docs"] if d["row"] == r["id"] and not d["skipped"]]
    kids = collections.defaultdict(lambda: ([], []))
    for x in prs:
        kids[group(x["probe"])][0].append(x)
    for d in sms:
        kids[group(d["path"])][1].append(d)
    children = []
    for g, (kp, ks) in sorted(kids.items()):
        cells = {}
        for f in fmts:
            fid = FID[f["col"]]
            if fid in na:
                continue
            cells[fid] = cell([x for x in kp if x["col"] == f["col"]], [d for d in ks if f["col"] in d["formats"]])
        children.append({"id": f"{r['id']}/{g}", "label": g, "cells": cells,
                         "evidence": {"probes": sorted({x["probe"] for x in kp}), "smoke": sorted(d["path"] for d in ks)}})
    node = {"id": r["id"], "label": r["label"], "na": na,
            "baseline": {FID[c]: base["rows"][r["label"]][i] for i, c in enumerate(BASE_COLS)}}
    if children:
        node["children"] = children
    else:  # no evidence at all: an explicit not-yet row the LLM or a human can refine
        node["cells"] = {FID[f["col"]]: {"level": "N", "basis": "scripted", "note": "no probe or smoke evidence"}
                         for f in fmts if FID[f["col"]] not in na}
    features.append(node)

out = {
    "schema": 1,
    "meta": {
        "updated": "2026-12-04", "q2_version": probe["q2_version"],
        "test_tree": "main ecf1bec29 (smoke-all); Quarto 1 probes from dev-docs/feature-format-matrix at v1.11.6",
        "formats": [{"id": FID[f["col"]], "label": f["col"]} for f in fmts],
        "levels": {"D": "done and tested", "P": "partial", "N": "not yet", "-": "not applicable"},
        "basis": {"scripted": "set by scripts/seed_features.py from probe renders and smoke documents",
                  "llm": "set by an LLM audit; `note` says what it read",
                  "human": "set by a person"},
    },
    "features": features,
}
(proj / "features.json").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n")
print(f"wrote features.json: {len(features)} rows, {sum(len(f.get('children', [])) for f in features)} children")
