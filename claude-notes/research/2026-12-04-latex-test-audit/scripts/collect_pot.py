#!/usr/bin/env python3
"""Merge the review verdicts into feature-pot.json (the LaTeX audit's pot of candidate features).

usage: python3 scripts/collect_pot.py     (run anywhere; paths are relative to the audit directory)

The pot is the unsorted input to the hierarchy pass: every candidate feature once,
with where it was seen, how well it is tested, and suggested parents. A feature that
belongs under two parents lists the second in `also_under`; keep those few.
"""
import json, pathlib, re

proj = pathlib.Path(__file__).resolve().parent.parent
pot = {}


def slug(s):
    return re.sub(r"[^a-z0-9]+", "-", s.lower()).strip("-")


def add(name, **kw):
    key = slug(name)
    e = pot.setdefault(key, {"id": key, "name": name, "sources": [], "tests": [], "q1_candidates": []})
    e["sources"].extend(kw.pop("sources", []))
    for k, v in kw.items():
        if v not in (None, [], ""):
            e[k] = v
    return e


for f in sorted((proj / "data").glob("group-*.json")):
    g = json.loads(f.read_text())
    for ft in g["features"]:
        src = f"tex-review:{g['group']}" + (f":deepwiki#{ft['deepwiki_no']}" if ft.get("deepwiki_no") else ":extra")
        add(ft["name"], sources=[src], coverage=ft.get("coverage"), q2_status=ft.get("q2_status"),
            tests=[t["path"] for t in ft.get("tests", [])], q1_candidates=[c["path"] for c in ft.get("q1_candidates", [])],
            new_test_spec=ft.get("new_test_spec"), notes=ft.get("notes"), review_group=g["group"],
            deepwiki_no=ft.get("deepwiki_no"), format="latex")

out = {"schema": 1, "note": "Unsorted input to the hierarchy pass. `also_under` is limited to a few real cross-listings.",
       "n": len(pot), "features": sorted(pot.values(), key=lambda e: (e.get("review_group", ""), str(e.get("deepwiki_no") or "99").zfill(3), e["name"]))}
(proj / "feature-pot.json").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n")
by = {}
for e in out["features"]:
    by.setdefault(e.get("coverage", "?"), 0)
    by[e.get("coverage", "?")] += 1
print(out["n"], "pot entries;", by)
