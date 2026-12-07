---
title: 'Docker pre-study for the git-epochs demo image'
date: 2026-12-07
description: 'Answers to the ten scratch-container questions of block 5 (colima sizing, apt versions, noVNC, Chromium and VS Code under Xvfb on arm64, node-pty, rv and uv, legibility, image size), with the candidate image recipe; plan 5.0.'
---

Run on 2026-12-07 in scratch containers (`ge-prestudy-*`) on a resized colima VM, from [plan 5.0](../plans/2026-12-06-ge-demo-bundle-epic/05.0-docker-prestudy.md). No `q2` binary and no demo stories were involved.

## Verdict

**Blocks 5.1 to 5.5 can proceed as written, with six small corrections** (listed at the end). One of them matters: plan 5.4 reads the framebuffer through `#noVNC_canvas`, which does not exist in the apt `novnc` 1.3.0. Nothing found threatens the 2 GiB tarball budget (the pre-study image is 1.37 GB gzipped, before `q2` and the staged tree).

## Questions, criteria, and verdicts

| Q | Consumer | Question | Pass criterion | Verdict |
|---|---|---|---|---|
| Q1 | 5.1, README | VM big enough? | at least 6 CPUs, 10 GiB, `aarch64` | pass after resize |
| Q2 | 5.3, 5.4 | apt versions; Node 18 from `novnc`; `ss` | versions recorded | pass |
| Q3 | 5.4 | URL parameters, reconnect, viewer detection, port exposure | all yes | pass |
| Q4 | 5.4 | canvas size and color count | a threshold | pass, with a caveat |
| Q5 | 5.2, 5.3 | Playwright Chromium headed under Xvfb, `setWindowBounds` | works | pass |
| Q6 | 5.2, 5.3 | VS Code arm64, `--shm-size`, `setBounds`, clipboard | each recorded | pass; noVNC paste not tested |
| Q7 | 5.3 | `node-pty` build and zsh spawn | works; packages known | pass |
| Q8 | 5.3 | `rv sync`, `uv sync` | works; timings | pass |
| Q9 | 5.4 | legibility at two sizes | two screenshots | recorded; owner chooses |
| Q10 | 5.5 | image weight | sizes recorded | pass |

### Q1: colima sizing

Before the resize, `docker info --format '{{.NCPU}} {{.MemTotal}} {{.Architecture}}'` printed `2 2054770688 aarch64` (fail). After `colima stop && colima start --cpu 6 --memory 12 --disk 80` it printed `6 12514783232 aarch64` (pass). The disk used by a 5 GB image build was not measured separately; the committed pre-study container showed 5.34 GB (`docker image ls`) and `docker system df` reported 13.2 GB of images at peak. The host had 210 GiB free. After cleanup, `docker system df` shows only `ubuntu:24.04` (141 MB).

The Docker CLI on this machine fails with `docker-credential-desktop: executable file not found` on any pull from `~/.docker/config.json`. The pre-study worked around it with a scratch `DOCKER_CONFIG` (an empty `{}` config) plus `DOCKER_HOST=unix:///Users/gordon/.colima/default/docker.sock`. Plan 5.1's build command will hit the same error; see the corrections.

### Q2: apt versions on `ubuntu:24.04` arm64

| Package | Version |
|---|---|
| `xvfb` | 2:21.1.12-1ubuntu1.9 |
| `openbox` | 3.6.1-12build5 |
| `x11vnc` | 0.9.16-10 |
| `novnc` | 1:1.3.0-2 |
| `websockify` | 0.10.0+dfsg1-5build2 |
| `iproute2` | 6.1.0-1ubuntu6.4 |
| `xauth` | 1:1.1.2-1build1 |
| `zsh` | 5.9-6ubuntu2 |
| `lsof` | 4.95.0-1build3 |
| `procps` | 2:4.0.4-4ubuntu3.3 |

The install took 26 s. `novnc` pulls apt's `nodejs` 18.19.1 as `/usr/bin/node`, as the review expected; a Node 24 tarball unpacked to `/opt/node` with `/opt/node/bin` first on `PATH` wins (`node -v` printed v24.23.0). The plain image has no `ss`: `which ss` printed nothing before the install and `/usr/bin/ss` after (`iproute2`). The Node tarball is `.tar.xz`, so the image also needs `xz-utils` (the first attempt failed with `xz: Cannot exec`).

### Q3: noVNC viewer

Setup: Xvfb 1920x1200x24 on `:99`, openbox, an `xterm`, `x11vnc -display :99 -rfbport 5900 -localhost -shared -forever -nopw`, `websockify --web /usr/share/novnc 6080 localhost:5900`.

- `vnc.html?autoconnect=true&resize=scale&reconnect=true` connects without a click: the status text read `Connected (unencrypted) to <host>:99`. With a 1440x800 tab it scales the 1920x1200 framebuffer to 1280x800 (CSS size), as `resize=scale` should.
- `ss -Htn state established '( sport = :5900 )'` printed nothing before any browser connected and after a plain `curl` of `vnc.html`. With one headless Chromium viewer connected it printed one row; after that viewer closed it printed nothing. One earlier run printed 2 rows because an aborted run's viewer had not yet timed out, so a stale viewer can linger for a few seconds after a crash.
- Reconnect: with a viewer open, killing websockify dropped the established count to 0 (the page's status text still read "Connected" for the 2 s checked), and after a new websockify started the count returned to 1 within 8 s, with no click.
- Exposure: the container published only `-p 127.0.0.1:6080:6080`. From the host, `curl http://127.0.0.1:6080/vnc.html` returned 200 and `nc -z -w2 127.0.0.1 5900` failed (rc 1).

Not done: opening the URL in a real browser (the human check, below).

### Q4: canvas size and color count

The canvas has no id in noVNC 1.3.0 (`rfb.js` calls `document.createElement('canvas')` and sets none). Use `#noVNC_container canvas`. Its `width` and `height` are the framebuffer's (1920x1200) regardless of the tab size.

| Desktop state | Canvas | Distinct colors |
|---|---|---|
| empty openbox desktop | 1920x1200 | 1 |
| `xterm` with text | 1920x1200 | 3830 |
| headed Chromium window (openbox) | 1920x1200 | 13185 |
| headed Chromium window (no window manager) | 1920x1200 | 10645 |

Threshold: a healthy viewer has the framebuffer's size (1920x1200; an unconnected canvas was not measured) and, once the demo's windows are open, more than 100 colors. **Caveat:** an empty desktop is one flat color, so the color test alone cannot tell a healthy empty desktop from a dead viewer; plan 5.4's smoke test must open a window first (or rely on the canvas size and the `ss` count).

### Q5: Chromium under Xvfb

`npx playwright install --with-deps chromium` works on arm64: 16 s, and `~/.cache/ms-playwright` is 698 MB (Chromium 159, headless shell, ffmpeg). Headed Chromium starts under Xvfb with `--no-sandbox`. CDP `Browser.setWindowBounds` (after `windowState: normal`) set `{left: 300, top: 200, width: 900, height: 600}` and `getWindowBounds` returned it, both with openbox running and with no window manager; `xwininfo` showed `900x600+300+200` without a manager. A first-run Chromium window shows its welcome or sign-in page, not the `data:` URL, unless `--no-first-run` and a startup URL are given (the Q9 screenshots show it); the demo code passes its own flags.

### Q6: VS Code

- `downloadAndUnzipVSCode({ version: '1.101.2', platform: 'linux-arm64' })` fetched 143 MB in 22 s; the unpacked tree is 413 MB. (`fetch-vscode.mjs` itself was not run: it needs the repository's `tsx` and `e2e/helpers/launch.ts`, and `launch.ts` calls the same function with the host platform.)
- It starts under Xvfb with `--no-sandbox --disable-gpu`; the window title read "tmp - Visual Studio Code \[Superuser\]" at 1200x800.
- `--shm-size`: 64m, 1g and 2g all passed (the window opened, `setBounds` and the clipboard worked). This tested an idle VS Code only; a heavy session was not tried. 64m is enough for starting up.
- Electron `BrowserWindow.setBounds({x:100,y:80,width:1100,height:700})` took effect with openbox and without any window manager (bounds read back identical after 1.5 s, `xwininfo` showed `1100x700+100+80`).
- Electron `clipboard.writeText` followed by `readText` round-tripped (`clip-roundtrip-ok`) under both. **Not tested:** pasting through noVNC's clipboard panel into the focused window (it needs a human at the panel); plan 5.2 keeps it.

### Q7: `node-pty`

On `ubuntu:24.04`, `npm i node-pty@1.1.0` fails without a toolchain (`gyp ERR! not ok`; there is no arm64 prebuild), and succeeds after `apt-get install python3 make g++` (2 s with a warm npm cache) with `build/Release/pty.node` present. A spawned `zsh -c 'echo pty-ok $0; tty'` returned `pty-ok /usr/bin/zsh`, `/dev/pts/0`, exit 0 with `SHELL=/usr/bin/zsh`, and `pty-ok zsh` with `SHELL` unset (the fallback `zsh` found on `PATH`). npm 11 printed an `install-scripts` warning ("Run `npm install-scripts ls`") but still ran the build. Deviation: the test installed `node-pty@1.1.0` alone, not the repository's `npm ci`; the full workspace install was not run.

### Q8: `rv sync` and `uv sync`

On noble with apt `r-base-core` (R 4.3.3, 10 s to install) and the journal's `rproject.toml` and `rv.lock`:

- `rv` 0.23.3 (the `aarch64-unknown-linux-gnu` release tarball) `rv sync`: 12 s cold, 23 packages: 20 binary and 3 source (for example `xfun` 0.62), so it did compile some packages and no extra system library was needed for those. It installed to `rv/library/4.3/aarch64/noble` (36 MB).
- A second `rv sync` after deleting `rv/library`: 0 s (the package cache is warm).
- `uv` 0.13.13 (installed with the astral script) `uv sync`: 3 s; `.venv` is 443 MB.

### Q9: legibility

Screenshots of the noVNC tab (an `xterm` at font size 11 and a Chromium window), saved next to this note in `2026-12-07-ge-demo-docker-prestudy-images/`:

- `q9-1920x1200-scaled-into-1440x800.png` (143 KB): the 1920x1200 desktop scaled to 1280x800 in a 1440x800 tab (scale factor 0.67). Text is readable but small.
- `q9-1440x900-native.png` (229 KB): a 1440x900 desktop at scale 1. Text is crisp and clearly larger.

My reading: the native 1440x900 desktop reads noticeably better for text-heavy windows, and a 1920x1200 desktop scaled down loses legibility. The default belongs to plan 5.4; Gordon makes the call.

### Q10: image size

The container holding everything above (apt packages, R, Node 24, Playwright Chromium, VS Code 1.101.2, `node-pty`, `uv`, `rv`, the journal's `rv/library` and `.venv`) committed to 5.34 GB (`docker image ls`; the apt layers and caches are not trimmed). `docker save | gzip | wc -c` gave **1,368,910,250 bytes (1.37 GB)** in 24 s. The 2 GiB budget therefore has about 0.6 GB for `q2` and the staged tree, and trimming apt lists and `/tmp` (not done here) will give more. Largest parts: Chromium 698 MB, `.venv` 443 MB, VS Code 413 MB, `node_modules` 86 MB, `rv/library` 36 MB.

## Candidate image recipe (draft for plan 5.3)

Grouped by kind; every command ran in this pre-study.

**apt packages:** `xvfb openbox x11vnc novnc websockify iproute2 xauth zsh lsof procps xterm curl ca-certificates xz-utils python3 make g++ git r-base-core` and `x11-utils` (for `xwininfo`, optional). `npx playwright install --with-deps chromium` installed the Chromium and Electron runtime libraries as well; the demo's `Dockerfile` should name them, or keep that command.

**Node:** `curl -sL https://nodejs.org/dist/<v>/node-<v>-linux-arm64.tar.xz | tar -xJ -C /opt`, then `PATH=/opt/node/bin:$PATH` before `/usr/bin` (the repository's `.nvmrc` says 24; v24.23.0 was current).

**`uv`:** `curl -LsSf https://astral.sh/uv/install.sh | UV_INSTALL_DIR=/usr/local/bin sh` (0.13.13). Pin a version in the Dockerfile.

**`rv`:** `curl -sL https://github.com/A2-ai/rv/releases/download/v0.23.3/rv-v0.23.3-aarch64-unknown-linux-gnu.tar.gz | tar -xz -C /usr/local/bin`.

**R:** apt `r-base-core` is R 4.3.3 on noble and satisfies `r_version = "4.3"`.

**Browsers and VS Code:** `npx playwright install --with-deps chromium`; `downloadAndUnzipVSCode({ version: '1.101.2', platform: 'linux-arm64' })` (or `fetch-vscode.mjs` on the staged tree).

**Environment and runtime:** `DISPLAY=:99`; `SHELL=/bin/zsh`; start order Xvfb, openbox (optional for window placement; both CDP and Electron placement also work without it), `x11vnc -display :99 -rfbport 5900 -localhost -shared -forever -nopw`, `websockify --web /usr/share/novnc 6080 localhost:5900`; publish only `-p 127.0.0.1:6080:6080`; `--shm-size` of 1g is a safe default (64m also passed); VS Code flags `--no-sandbox --disable-gpu`, Chromium flag `--no-sandbox`.

## Corrections the answers imply

1. **5.4:** replace `#noVNC_canvas` with `#noVNC_container canvas` (the apt noVNC 1.3.0 gives the canvas no id), and make the smoke test open a window first because an empty desktop is one flat color. The sentence is in `05.4-novnc-view.md`, the checklist item that writes `demo/image/tests/viewer-smoke.mjs`.
2. **5.4:** viewer detection with `ss -Htn state established '( sport = :5900 )'` is verified; note that a crashed viewer can linger a few seconds.
3. **5.1 and the README:** a stock Docker CLI install with a stale `credsStore` fails to pull (`docker-credential-desktop` missing under colima). Mention the `DOCKER_CONFIG` workaround or a check, and `docker info` against `DOCKER_HOST` for colima.
4. **5.3:** add `xz-utils` to the apt list (Node's tarball is `.tar.xz`); `python3 make g++` are required for `node-pty` (no arm64 prebuild); `rv` and `uv` can be pinned as above; apt's Node 18 stays shadowed by `/opt/node/bin` first on `PATH`.
5. **5.3:** after `docker commit`-style layering the image is 5.3 GB uncompressed; use `rm -rf /var/lib/apt/lists/*` and `--no-install-recommends`, and run `rv sync` knowing 3 of 23 packages compile from source.
6. **5.2:** the noVNC clipboard-paste path (Q6) is still untested and stays in 5.2; `fetch-vscode.mjs` itself was not run (only the function it calls).

## Follow-ups not implemented

- The Join session paste through noVNC's clipboard panel (5.2).
- A heavy VS Code session at `--shm-size=64m` (5.2 or 5.3).
- The full-workspace `npm ci` on arm64 (5.3's gate).
- A cold timing of the whole image build.

## Human checks

Deferred to Gordon, as the plan says: open `http://127.0.0.1:6080/vnc.html?autoconnect=true&resize=scale&reconnect=true` once in a real browser against a running container, and look at the two Q9 screenshots. The agent confirmed connection only through headless Chromium.

## Cleanup

Scratch containers and images were named `ge-prestudy-*`; all were removed, plus the two untagged layers `docker commit` left behind (the VM had no other images). The scratch `DOCKER_CONFIG` is at `target/ge-demo-prestudy/dockercfg` (gitignored). `docker system df` afterwards: one image (`ubuntu:24.04`, 141 MB), no containers, no volumes.
