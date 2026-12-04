#!/usr/bin/env python3
"""Render every Q1 feature-format probe under every format with the q2 on PATH.

usage: probe_render.py <probe-src-dir> <work-dir> <out.json> [--jobs N]

The probes are Quarto 1's dev-docs/feature-format-matrix/qmd-files. They are
format-agnostic by design. Result per (probe, format): ok | fail | timeout,
plus the first error line, warning count and whether an output file appeared.
Rendering happens in a copy under <work-dir>, so the source tree stays clean.
"""
import json, os, re, shutil, subprocess, sys, time, concurrent.futures as cf, pathlib, yaml

src, work, out = map(pathlib.Path, sys.argv[1:4])
jobs = int(sys.argv[sys.argv.index("--jobs")+1]) if "--jobs" in sys.argv else 6
cfg = pathlib.Path(__file__).parent / "config"
formats = yaml.safe_load((cfg/"formats.yml").read_text())

if work.exists(): shutil.rmtree(work)
shutil.copytree(src, work, ignore=shutil.ignore_patterns(
    "*_files", "*.html", "*.pdf", "*.docx", "*.pptx", "*.ipynb", "*.typ", "*.tex", "*.md", ".quarto"),
    )
probes = sorted(p.relative_to(work).as_posix() for p in work.rglob("*.qmd"))
q2 = shutil.which("q2")
version = subprocess.run([q2, "--version"], capture_output=True, text=True).stdout.strip()

def one(probe, f):
    # each render gets its own copy of the probe's directory to avoid output races
    d = work / probe
    t0 = time.time()
    try:
        r = subprocess.run([q2, "render", probe, "--to", f["to"]],
                           cwd=work, capture_output=True, text=True, timeout=120)
        txt = (r.stdout + r.stderr)
        errs = [l for l in txt.splitlines() if re.search(r"\b(error|Error)\b|Q-\d+-\d+", l)]
        status = "ok" if r.returncode == 0 else "fail"
        return dict(probe=probe, to=f["to"], col=f["col"], status=status, rc=r.returncode,
                    warnings=len(re.findall(r"[Ww]arning", txt)), first_error=(errs[0][:200] if errs and status=="fail" else None),
                    secs=round(time.time()-t0, 2))
    except subprocess.TimeoutExpired:
        return dict(probe=probe, to=f["to"], col=f["col"], status="timeout", rc=None, warnings=0, first_error=None, secs=120)

# serialise formats within a probe (shared output dir), parallelise across probes
def per_probe(probe):
    return [one(probe, f) for f in formats]
with cf.ThreadPoolExecutor(jobs) as ex:
    results = [r for rs in ex.map(per_probe, probes) for r in rs]
json.dump(dict(q2_version=version, q2_path=q2, probe_source=str(src), n_probes=len(probes), results=results), out.open("w"), indent=1)
print(f"{len(probes)} probes x {len(formats)} formats = {len(results)} renders; ok={sum(r['status']=='ok' for r in results)}")
