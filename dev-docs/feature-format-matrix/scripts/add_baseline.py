#!/usr/bin/env python3
"""Attach a baseline snapshot (Andrew's chart at a date) to every top-level feature of features.json.

usage: add_baseline.py <baseline.json>      e.g. baseline-andrew-2026-11-24.json
Each top-level node gets baselines[<date>] = {format id: level}. A row that exists only in the
baseline (Andrew added "Manuscript projects" on 2026-11-24) is created, with cells from the
baseline (`L` = planned for 2.1, basis human). Migrates the old single `baseline` key.
"""
import json, pathlib, sys

proj = pathlib.Path(__file__).resolve().parent.parent
b = json.loads(pathlib.Path(sys.argv[1]).read_text())
feat = json.loads((proj / "features.json").read_text())
ids = [f["id"] for f in feat["meta"]["formats"]]
ALIAS = {"PDF(LaTeX)": "PDF (LaTeX)"}
label2id = {f["label"]: f["id"] for f in feat["meta"]["formats"]}
nodes = {n["label"]: n for n in feat["features"]}
for n in feat["features"]:
    if "baseline" in n:  # migrate
        n.setdefault("baselines", {})["2026-11-10"] = n.pop("baseline")
for label, s in b["rows"].items():
    lv = {ids[i]: s[i] for i in range(len(ids))}
    if label not in nodes:
        node = {"id": "manuscript" if "Manuscript" in label else label.lower().replace(" ", "-"), "label": label,
                "na": [f for f, c in lv.items() if c == "-"], "cells": {
                    f: {"level": c, "basis": "human", "note": "Andrew, 2026-11-24: planned for 2.1 (q2 parses type: manuscript, warns, renders each file as a plain document)"}
                    for f, c in lv.items() if c != "-"}}
        feat["features"].append(node); nodes[label] = node
    nodes[label].setdefault("baselines", {})[b["date"]] = lv
feat["meta"]["levels"]["L"] = "planned for 2.1 (after the first release); excluded from the percent"
(proj / "features.json").write_text(json.dumps(feat, indent=1, ensure_ascii=False) + "\n")
print("baseline", b["date"], "attached;", len(feat["features"]), "top-level rows")
