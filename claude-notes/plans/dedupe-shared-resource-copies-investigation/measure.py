#!/usr/bin/env python3
"""Measure redundant resource copies in a website render (bd-7fvkqpwe).

Usage: measure.py <path-to-q2> <new-empty-work-dir>

1. `resources:` inherited from `_metadata.yml`: counts how many entries the
   render manifest holds for one shared file. The same list drives
   `copy_resources_to_output_dir`, so N entries means N copies.
2. Page-emitted copies: times a render where every page shows the same large
   image against one where every page shows the same tiny image. The gap is
   the cost of the copies.
"""
import json, os, subprocess, sys, time
from collections import Counter
from pathlib import Path

q2, work = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
PAGES, BIG, REPS = 100, 20_000_000, 3

def site(name, image_bytes, metadata=False):
    d = work / name
    (d / "docs").mkdir(parents=True)
    (d / "_quarto.yml").write_text(
        'project:\n  type: website\nquarto-required: "^2"\nwebsite:\n  title: repro\n')
    (d / "index.qmd").write_text("---\ntitle: Home\n---\n\nHome.\n")
    (d / "docs/shared.png").write_bytes(os.urandom(image_bytes))
    for i in range(PAGES):
        body = "Text." if metadata else "![shared](shared.png)"
        (d / f"docs/p{i}.qmd").write_text(f"---\ntitle: Page {i}\n---\n\n{body}\n")
    if metadata:
        (d / "docs/file.txt").write_text("x\n")
        (d / "docs/_metadata.yml").write_text("resources: [file.txt]\n")
    return d

def render(d):
    t = time.perf_counter()
    r = subprocess.run([q2, "render"], cwd=d, capture_output=True, text=True)
    dt = time.perf_counter() - t
    if r.returncode:
        sys.exit(f"render failed in {d}:\n{r.stdout}\n{r.stderr}")
    return dt

meta = site("metadata-resources", 100, metadata=True)
render(meta)
manifest = json.loads((meta / ".quarto/render-manifest.json").read_text())
counts = Counter(e["output"] for e in manifest["resources"])
print(f"_metadata.yml resources: {PAGES} pages, manifest entries: {dict(counts)}")

small, big = site("small-image", 100), site("big-image", BIG)
for d in (small, big):
    render(d)  # warm caches
ts = {"small": [], "big": []}
for _ in range(REPS):
    ts["small"].append(render(small))
    ts["big"].append(render(big))
s, b = min(ts["small"]), min(ts["big"])
print(f"shared image, {PAGES} pages: 100 B best {s:.2f}s, {BIG//10**6} MB best {b:.2f}s, "
      f"gap {b-s:.2f}s = {(b-s)/PAGES*1000:.1f} ms/page")
print("all runs:", {k: [round(x, 2) for x in v] for k, v in ts.items()})
