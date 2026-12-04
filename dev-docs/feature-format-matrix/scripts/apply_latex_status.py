#!/usr/bin/env python3
"""Replace the PDF (LaTeX) and Beamer cells of features.json with the TeX-build evidence.

usage: apply_latex_status.py        (run from anywhere)

Inputs: feature-pot.json (LLM review verdicts per feature), review/tex/docs.json (per-document
run status on the feature/tex-output build), scripts/config/latex-row-map.yml.
Rule for a feature's `pdf` cell (basis llm):
  tests all pass and coverage is strong or adequate -> D
  some test passes                                  -> P
  otherwise (no test, only expected failures/skips) -> N
Exception: the Beamer entry sets the `beamer` cell (not `pdf`), capped at P (four documents).
The old scripted `pdf`/`beamer` cells came from a q2 without TeX support, so they are dropped.
Rerunning replaces earlier `latex:` children, so it is idempotent.
"""
import json, pathlib, yaml

proj = pathlib.Path(__file__).resolve().parent.parent
feat = json.loads((proj / "features.json").read_text())
pot = json.loads((proj / "feature-pot.json").read_text())["features"]
docs = {d["path"]: d for d in json.loads((proj / "review/tex/docs.json").read_text())}
rmap = yaml.safe_load((proj / "scripts/config/latex-row-map.yml").read_text())
rows = {r["id"]: r for r in feat["features"]}


def row_for(e):
    n = e.get("deepwiki_no")
    if n is not None and str(n) in rmap["by_number"]:
        return rmap["by_number"][str(n)]
    return next((v for k, v in rmap["by_name_prefix"].items() if e["name"].startswith(k)), None)


def status_of(path):
    d = docs.get(path) or docs.get(path if path.startswith("tex/") else "tex/" + path)
    return d["status"] if d else None


# drop stale cells and earlier latex children
for r in feat["features"]:
    r["children"] = [c for c in r.get("children", []) if not c["id"].startswith(f"{r['id']}/latex:")]
    for c in r["children"]:
        for f in ("pdf", "beamer"):
            c.get("cells", {}).pop(f, None)

unmapped, counts = [], {"D": 0, "P": 0, "N": 0}
for e in pot:
    rid = row_for(e)
    if not rid:
        unmapped.append(e["name"]); continue
    sts = [status_of(t) for t in e.get("tests", [])]
    sts = [s for s in sts if s]
    npass = sts.count("pass")
    strong = e.get("coverage") in ("strong", "adequate")
    lvl = "D" if sts and npass == len(sts) and strong else "P" if npass else "N"
    col = "pdf"
    if e["name"].startswith("Beamer"):
        col, lvl = "beamer", ("P" if lvl == "D" else lvl)
    counts[lvl] += 1
    note = (f"{npass}/{len(sts)} tex smoke docs pass on feature/tex-output; coverage {e.get('coverage')}; "
            f"{e.get('q2_status') or 'status unknown'}")
    node = {"id": f"{rid}/latex:{e['id']}", "label": e["name"],
            "cells": {col: {"level": lvl, "basis": "llm", "note": note[:300]}},
            "evidence": {"tests": e.get("tests", []), "q1_candidates": e.get("q1_candidates", []),
                         "coverage": e.get("coverage")}}
    if col == "pdf" and e.get("deepwiki_no") is not None:
        node["deepwiki"] = e["deepwiki_no"]
    rows[rid].setdefault("children", []).append(node)

feat["meta"]["latex_status"] = {
    "build": "feature/tex-output tip 9e7e711c7, TinyTeX on PATH, SMOKE_FILTER=tex/",
    "run": "97 docs: 56 pass, 36 expected-fail, 5 skipped, 0 failed",
    "rule": "see scripts/apply_latex_status.py"}
(proj / "features.json").write_text(json.dumps(feat, indent=1, ensure_ascii=False) + "\n")
print("applied", counts, "unmapped:", unmapped)
