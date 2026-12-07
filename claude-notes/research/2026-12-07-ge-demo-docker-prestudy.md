---
title: 'Docker pre-study for the git-epochs demo image'
date: 2026-12-07
description: 'Questions, pass criteria, and (once run) answers for the scratch-container pre-study of block 5; plan 5.0.'
---

Status: **questions written, nothing run yet.** The colima VM is too small (Q1 failed), so the experiments wait for the owner's resize. See [plan 5.0](../plans/2026-12-06-ge-demo-bundle-epic/05.0-docker-prestudy.md).

## Questions and pass criteria

| Q | Consumer | Question | Pass criterion |
|---|---|---|---|
| Q1 | 5.1, README | Is the resized VM big enough? | `docker info --format '{{.NCPU}} {{.MemTotal}} {{.Architecture}}'` reports at least 6 CPUs, 10 GiB, `aarch64`; record disk used by a 5 GB build and free space in `docker system df` |
| Q2 | 5.3, 5.4 | Which apt versions of `xvfb`, `openbox`, `x11vnc`, `novnc`, `websockify`, `iproute2`, `xauth`, `zsh`, `lsof`, `procps` on `ubuntu:24.04` arm64? Does `novnc` pull apt's `nodejs`, and does Node 24 first on `PATH` win? Does the plain image lack `ss`? | Versions recorded; the Node precedence confirmed |
| Q3 | 5.4 | Does the noVNC URL `vnc.html?autoconnect=true&resize=scale&reconnect=true` connect without a click, scale, and reconnect after a websockify restart? Does `ss -Htn state established '( sport = :5900 )'` print nothing before a viewer connects (also after a `curl` of `vnc.html`) and one row per viewer after? Does only `-p 127.0.0.1:6080:6080` suffice, and does host `nc -z 127.0.0.1 5900` fail? | All yes |
| Q4 | 5.4 | Canvas size and distinct-color count of `#noVNC_canvas` for an empty desktop, an `xterm` with text, and a Chromium window | A threshold separating healthy from dead viewer |
| Q5 | 5.2, 5.3 | Does `npx playwright install --with-deps chromium` work on arm64 (size)? Does headed Chromium start under Xvfb with `--no-sandbox`? Does CDP `Browser.setWindowBounds` place a popup with and without openbox? | Works; behavior recorded |
| Q6 | 5.2, 5.3 | Does a linux-arm64 VS Code 1.101.2 download and start under Xvfb with `--no-sandbox --disable-gpu` at the layout's size, with `--shm-size` 64m, 1g, 2g? Does `BrowserWindow.setBounds` work with and without openbox? Does an Electron clipboard round trip work, and does noVNC clipboard paste reach the focused window? | Each recorded |
| Q7 | 5.3 | Does `npm ci` build `node-pty` on `ubuntu:24.04` (packages, time), and does it spawn `zsh` with and without `SHELL`? | Works; packages and time recorded |
| Q8 | 5.3 | Does `rv sync` on the journal's `rproject.toml` work with apt R 4.3.3 (binary or source, libraries, cold and warm time)? Does `uv sync` work (time)? Sizes of `rv/library` and `.venv`? | Recorded |
| Q9 | 5.4 | How legible is text in the tab at 1920x1200 scaled into 1440x800 versus 1440x900 native? | Two screenshots under 500 KB each, for the owner |
| Q10 | 5.5 | What does the image weigh (`docker image ls`, `docker save \| gzip \| wc -c`)? | Sizes recorded; 2 GiB risk judged |

## Q1 result

```text
$ docker info --format '{{.NCPU}} {{.MemTotal}} {{.Architecture}}'
2 2054770688 aarch64
```

**Fail:** 2 CPUs and about 1.9 GiB. The owner must run `colima stop && colima start --cpu 6 --memory 12 --disk 80`.
