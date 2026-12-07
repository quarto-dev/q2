---
title: 'git-epochs demo bundle: acceptance runbook and results'
date: 2026-12-06
description: 'The runbook for running the demo bundle on a second macOS account with no repository checkout (acceptance gate 2, D14), a condensed copy-paste version, and the result table.'
status: draft
---

Plan: [4.1 clean-account run](../plans/2026-12-06-ge-demo-bundle-epic/04.1-clean-account-run.md), decision D14 of the
[demo bundle epic](../plans/2026-12-06-ge-demo-bundle.md). Plan 4.2 reuses the result-table columns.

## What this run proves

A colleague who has never seen the repository can unpack the tarball, run `--check` and `--bootstrap`, and play all three
stories. The second account has no `~/src/q2`.

A second account on the same Mac is not a bare machine. It shares `/opt/homebrew`, its formulas, and the Command Line
Tools. Two consequences:

- The Homebrew steps of `--bootstrap` are no-ops, and a `brew install` of anything still missing can fail on
  permissions, because Homebrew expects one owner for its prefix. Plan 3.2's stub harness verifies the Homebrew install
  paths, not this run.
- The run does exercise what a bare account can lack: `brew shellenv` is not in the account's `PATH` (the script must
  find `/opt/homebrew/bin/brew` itself), there is no `~/.local/bin`, and none of the bundle-local state exists.

## Pass criteria

The run passes when all of these hold:

1. `./run-demo.sh --check` ends with `all prerequisites present` after `--bootstrap`.
2. `./run-demo.sh stories --fast` exits 0 and its summary prints a `pass` line for each of `hub-browser`,
   `hub-vscode-host` and `hub-vscode-clone` (the default sequence), followed by a `total` line.
3. No story logged an invariant violation: `grep -c invariant <bundle>/state/<preset>/logs/events.jsonl` prints `0` for
   each preset. Plan 3.3 truncates each file at the start of a run, so the files hold only this run.
4. `./run-demo.sh play hub-browser` opens the playground and quits cleanly on Ctrl-C.

Where plan 4.1's checklist says "pass lines in events.jsonl", the pass lines are in the summary that the demo prints
(`pass  <preset>  <duration>`, from `summarize` in `demo/src/sequence.ts`), because the event log records no pass event.
The event log supplies the invariant check.

## Transport

The tarball and its `.sha256` come from the local output directory of `cargo xtask build-ge-demo-bundle`
(`target/ge-demo-bundle/` by default, or the `--out` directory), not from a release: Gordon creates the release after
plan 4.3. Copy both files to `/Users/Shared/`, which sets no quarantine attribute.

To test the quarantine route, do one of these, and record which:

- Download a draft release asset in the second account's Safari.
- Run `xattr -w com.apple.quarantine '0081;00000000;Safari;' <file>` on the copy.

Test both extraction routes: double-click the tarball in Finder (which sets `com.apple.quarantine` on the extracted
files) and `tar xzf` in Terminal (which does not). Run the quarantine workaround from the release notes exactly as
written.

## Runbook

`<bundle>` stands for the directory name `ge-demo-<commit>-darwin-arm64`.

| # | Step | Command (second account, Terminal) | Expected |
|---|------|------------------------------------|----------|
| 1 | Identify the machine | `sw_vers; uname -m` | macOS version; `arm64` |
| 2 | Verify the download | `cd ~/Desktop && cp /Users/Shared/<bundle>.tar.gz* . && shasum -a 256 -c <bundle>.tar.gz.sha256` | `<bundle>.tar.gz: OK` |
| 3 | Extract (Terminal route) | `tar xzf <bundle>.tar.gz && cd <bundle>` | no output; directory has `run-demo.sh`, `bin/`, `repo/` |
| 4 | Signature and quarantine | `codesign -dv bin/q2; xattr -l bin/q2` | an ad-hoc or linker signature; no `com.apple.quarantine` line |
| 5 | Clear quarantine if present | `xattr -dr com.apple.quarantine .` | no output |
| 6 | Check before bootstrap | `./run-demo.sh --check` | `ok` or `MISSING` per prerequisite, each MISSING with a fix command |
| 7 | Bootstrap | `./run-demo.sh --bootstrap` (answer `y` to each prompt) | one `== <title>` block per missing item, then `Checking again:` |
| 8 | Check after bootstrap | `./run-demo.sh --check` | `all prerequisites present` |
| 9 | Stories | `./run-demo.sh stories --fast` | three story windows in turn; summary with three `pass` lines; exit 0 |
| 10 | Invariants | `grep -c invariant state/*/logs/events.jsonl` | `0` for each file |
| 11 | Playground | `./run-demo.sh play hub-browser` | the playground starts; Ctrl-C stops it |

Record the size and duration of each first-run download that step 7 reports (Chromium, VS Code, npm packages, rv
packages in step 9).

## Condensed version for the second account

Gordon copies this to the other account. It is shown in the conversation as well.

````text
1. Copy the bundle and verify it (replace <bundle> with the directory name):
```
cd ~/Desktop && cp /Users/Shared/<bundle>.tar.gz* . && shasum -a 256 -c <bundle>.tar.gz.sha256
```
Expect: <bundle>.tar.gz: OK
2. Extract and enter it:
```
tar xzf <bundle>.tar.gz && cd <bundle>
```
Expect: no output.
3. Clear quarantine if present, and note the macOS and signature details:
```
xattr -dr com.apple.quarantine . ; sw_vers; uname -m; codesign -dv bin/q2
```
Expect: arm64 and a signature line.
4. Check the prerequisites:
```
./run-demo.sh --check
```
Expect: ok or MISSING lines, each MISSING with a fix command.
5. Install what is missing (answer y to each prompt):
```
./run-demo.sh --bootstrap
```
Expect: ends with all prerequisites present.
6. Play the three stories quickly:
```
./run-demo.sh stories --fast
```
Expect: a summary with three pass lines; exit 0.
7. Count invariant violations:
```
grep -c invariant ~/Desktop/<bundle>/state/*/logs/events.jsonl
```
Expect: 0 for each file.
8. Free play, then press Ctrl-C:
```
./run-demo.sh play hub-browser
```
Expect: the playground opens.
Pass: step 5 ends with all prerequisites present, step 6 shows three pass lines, step 7 prints 0 for each file.
Send back: the terminal output of steps 4 to 7 and anything confusing.
````

## Results

Not yet run. Gordon runs the condensed steps on the second account and pastes the output back. Columns match plan 4.2.

| step | command | expected | actual (paste, or the path of a saved file) | duration | pass/fail | owner plan if fail |
|---|---|---|---|---|---|---|
| `sw_vers` | `sw_vers` | macOS version | | | | |
| `uname -m` | `uname -m` | `arm64` | | | | |
| `codesign -dv bin/q2` | `codesign -dv bin/q2` | a signature line | | | | |
| quarantine and transport | `xattr -l bin/q2`; record how the tarball was transported | recorded | | | | |
| `--check` before | `./run-demo.sh --check` | MISSING lines for anything the account lacks | | | | |
| `--bootstrap` | `./run-demo.sh --bootstrap` | installs what is missing | | | | |
| `--check` after | `./run-demo.sh --check` | `all prerequisites present` | | | | |
| first-run downloads (size, duration) | from `--bootstrap` and the first story | recorded | | | | |
| `stories --fast` | `./run-demo.sh stories --fast` | three `pass` lines, exit 0 | | | | |
| invariants | `grep -c invariant state/*/logs/events.jsonl` | `0` | | | | |
| `play hub-browser` | `./run-demo.sh play hub-browser` | playground opens | | | | |

### Findings

Browser-editor scroll scan (plan 1.5). Plan 4.2's second-account run failed all three default stories with
`no row holding "humidity." after scrolling`. Measured on this machine, one wheel gesture of 514 points scrolled the
browser Monaco by 650 points (a ratio of about 1.26), more than one pane. A scan that asks for 0.8 of the pane therefore
steps over rows, and the narrow pane (many wrapped rows) makes that likelier. The fix clamps the real distance of a
gesture to one pane (`scanStep`, with the ratio measured per gesture), gives browser editors the Cmd/Ctrl+F fallback,
waits for the editor to settle after a document replacement, and writes `scroll-failed-<who>-<time>.txt` on a failure.
The same step-over also broke `scrollUntilShown` in `hub-vscode-clone` at 1440 by 900 (`maurice-replies`); it uses the
same clamp now. The second-account confirmation is the owner's step (plan 1.5, Deferred to the owner).

## Small-display run (plan 4.2)

Plan: [4.2 small-display run](../plans/2026-12-06-ge-demo-bundle-epic/04.2-small-display-run.md), acceptance gate 3 of
D14. The question: do the scaled layout and content of block 1 work on a real small display, not only through
`--display`?

### Bundle under test

The bundle must include plan 1.2 (the scaled fonts and VS Code zoom). Plan 4.1's bundle predates it, so rebuild before
the run. When only demo sources changed since plan 4.1's bundle, `cargo xtask build-ge-demo-bundle --skip-build` re-stages
it, because the demo sources are staged from source. Otherwise build it fully. Record the commit from `MANIFEST.json` in
the results below.

Commit under test: not yet recorded (the owner rebuilds before the run).

### Display sizes

| Size | Why | Expected warning |
|---|---|---|
| 1440 by 900 | The floor (D10): the smallest display the demo is designed for. | None. |
| 1280 by 800 | One size below the floor. | One sentence naming both sizes, once per story. |

The visible frame excludes the menu bar and the Dock, so compare window rectangles against the visible frame in the
`layout` event, not against the full screen. A real 1440 by 900 display must print no warning although its visible frame
is shorter than 900.

Reduce the display with System Settings, Displays, a scaled resolution, or a display-mirroring tool, and restore it
afterward. Only the owner can do this; the agent cannot change the display or see its windows.

### Commands per size

Run these from the bundle directory, in this order, at each size:

1. `./run-demo.sh --check`: its `Display` line shows the size and the warning below the floor.
2. `./run-demo.sh stories --fast`: all stories, every window shown, no captions.
3. `./run-demo.sh play hub-browser`: the playground; Ctrl-C to quit.
4. At 1440 by 900 only, a paced story: `./run-demo.sh stories --presets hub-browser`. `--fast` shows no captions and fills
   no strip, and the font scale affects that text most.

Two extra runs on the normal display compare simulation with reality:

5. `./run-demo.sh stories --fast --display 1440x900`, compared with step 2 on the real 1440 by 900 display.
6. `./run-demo.sh stories --fast --screen 1`, only when the Mac has one monitor, to confirm the clear out-of-range
   error from plan 1.1.

Between runs, the files `state/<preset>/logs/events.jsonl` hold the `layout` event of the latest run per preset (plan 3.3
truncates them per run), so copy or read them before the next run:

```bash
grep '"layout"' state/*/logs/events.jsonl
```

Take screenshots once the windows are placed, with `screencapture -x ~/Desktop/<size>-<run>.png`.

### What to look at

- Every window lies inside the visible frame, and none overlaps another.
- The terminal text and the strip text are legible.
- VS Code text is legible (zoom level -1 or -2 at these sizes).
- On a compact display (scale below 0.75) the browser editors open in markup view and the file tree is a drawer; the
  story still completes.

### Pass criteria

- Each run exits 0 and prints a `pass` line per story, and `grep -c invariant state/*/logs/events.jsonl` prints `0`.
- At 1440 by 900: no warning, and a verdict of "legible" for every story and the playground.
- At 1280 by 800: the warning appears, the run still completes, and the verdict records how legible it is.
- The real 1440 by 900 display and `--display 1440x900` produce the same rectangles, or the difference is recorded.

### Condensed version for the second account

Gordon copies this to the second account, with the bundle from plan 4.1 re-staged. It is shown in the conversation as
well. 
````text
1. At 1440x900 (System Settings, Displays), in Terminal:
```
cd ~/Desktop/<bundle> && ./run-demo.sh --check
```
Expect: Display 1440x900, no warning.
2. Stories; in a second tab, screencapture -x ~/Desktop/1440-stories.png mid-run:
```
./run-demo.sh stories --fast; grep '"layout"' state/*/logs/events.jsonl
```
Expect: three pass lines, one layout event per story.
3. Paced story (screenshot mid-story), then the playground (Ctrl-C quits):
```
./run-demo.sh stories --presets hub-browser; ./run-demo.sh play hub-browser
```
Expect: captions and strip text legible; playground opens.
4. Set 1280x800; repeat steps 1 to 3 (screenshots 1280-*):
Expect: a warning naming both sizes; stories still pass.
5. Restore the display, then compare with the simulation (and --screen 1 if one monitor):
```
./run-demo.sh stories --fast --display 1440x900; grep '"layout"' state/*/logs/events.jsonl
```
Expect: the same rectangles as step 2; --screen 1 gives a clear error.
Pass: no warning at 1440x900, warning at 1280x800, all legible, grep -c invariant state/*/logs/events.jsonl is 0.
Send back: Display line, warning text, layout lines, screenshot files, a verdict per story.
````

### Results

Not yet run. The columns are those of the plan 4.1 table plus the four small-display columns. Rows are every size
crossed with three runs.

| step | command | expected | actual (paste, or the path of a saved file) | duration | pass/fail | owner plan if fail | warning text | layout rectangles | screenshot paths | verdict |
|---|---|---|---|---|---|---|---|---|---|---|
| 1440x900 stories | `./run-demo.sh stories --fast` | three `pass` lines, no warning | | | | | | | | |
| 1440x900 playground | `./run-demo.sh play hub-browser` | playground opens | | | | | | | | |
| 1440x900 paced | `./run-demo.sh stories --presets hub-browser` | captions and strip legible | | | | | | | | |
| 1280x800 stories | `./run-demo.sh stories --fast` | three `pass` lines, warning | | | | | | | | |
| 1280x800 playground | `./run-demo.sh play hub-browser` | playground opens, warning | | | | | | | | |
| 1280x800 paced | `./run-demo.sh stories --presets hub-browser` | completes, warning | | | | | | | | |
| simulation vs real | `--display 1440x900` on the normal display | same rectangles as the real 1440x900 | | | | | | | | |
| single monitor | `--screen 1` | clear out-of-range error | | | | | | | | |

### Small-display findings

None yet.

## Docker image acceptance (plan 5.5, block 5 gate D20)

Plan: [5.5 image tarball, documentation, and acceptance](../plans/2026-12-06-ge-demo-bundle-epic/05.5-image-tarball-docs.md).

### The gate

Stated before the run:

- **G1.** All three stories pass `--fast` in the container.
- **G2.** The same from an image freshly loaded from the saved tarball: the image removed first, the builder cache pruned.
- **G3.** One paced run is watchable through the noVNC tab in Gordon's own browser, and judged legible.
- **G4.** The playground starts and accepts input in a terminal, a browser editor, and VS Code.

G1 and G2 run unattended on the maintainer's Mac. G3 and G4 need a person and a browser, so Gordon runs them.

### Commands

```sh
cargo xtask build-ge-demo-image --save
cd target/ge-demo-image && shasum -a 256 -c ge-demo-<commit>-linux-arm64.image.tar.gz.sha256
docker image rm ge-demo:<commit> && docker builder prune -f
docker load < ge-demo-<commit>-linux-arm64.image.tar.gz
mkdir -p out && docker run --rm --init --shm-size=2g -v "$PWD/out:/out" ge-demo:<commit> stories --fast
grep -c invariant out/*/logs/events.jsonl
```

### Condensed version for Gordon (G3 and G4)

````text
1. Paced run:
```
docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 ge-demo:<commit> stories --presets hub-browser
```
Open http://127.0.0.1:6080/vnc.html?autoconnect=true&resize=scale&reconnect=true
Expect: a countdown, then captions and windows you can follow. Note anything illegible.
Stop with Ctrl-C.
2. Playground, terminal and browser editor:
```
docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 ge-demo:<commit> play hub-browser
```
Open the same URL. Click the terminal, type `ls`, press Enter. Click the browser editor and type a few characters.
Use Control, not Command. Stop with Ctrl-C.
3. Playground, VS Code:
```
docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 ge-demo:<commit> play hub-vscode-host
```
Open the URL. Click into VS Code and type a few characters. Stop with Ctrl-C.
Paste back: what you saw, and anything that failed.
````

### Results

| step | command | expected | actual | duration | pass/fail | owner plan if fail |
|---|---|---|---|---|---|---|
| G1 | `stories --fast` in the built image | three `pass` lines, exit 0 | covered by the G2 run (same bytes) | | pass | |
| invariants | `grep -c invariant out/*/logs/events.jsonl` | `0` | 0, 0, 0 | | pass | |
| tarball size | `ls -l` | below 1.9 GiB | 1,384,807,989 bytes (1.29 GiB) | | pass | |
| checksum | `shasum -a 256 -c` | `OK` | `OK` | | pass | |
| G2 | `stories --fast` after `docker load` | three `pass` lines, exit 0 | three `pass` lines, `total 2m45s`, exit 0; load took 25 s | 167 s | pass | |
| G3 | paced run in Gordon's browser | legible | owner step, not run | | | |
| G4 | playground in terminal, browser editor, VS Code | accepts input | owner step, not run | | | |

## Docker image on x86_64 (plan 6.3)

Plan: [6.3 x86_64 image on a Windows machine](../plans/2026-12-06-ge-demo-bundle-wishlist/6.3-x86-image-on-windows.md).
The columns are those of the plan 5.5 table above. The agent's part ran on an x86_64 Windows machine, inside WSL2
(Ubuntu), with Docker Engine in the distribution, so the server is natively `linux/amd64` and nothing is emulated.

### The gate

Stated before the run:

- **X1.** All three stories pass `--fast` in the x86_64 container built here, with no invariant failures.
- **X2.** The same from an image freshly loaded from the saved tarball: the image removed first, the builder cache
  pruned.
- **X3.** The viewer URL answers with the printed command, and `docker stop` ends the container in under a second.
- **X4.** The arm64 path still works: `cargo xtask build-ge-demo-image --arch arm64` fails on this amd64 server with a
  message that names both architectures, and every arm64 unit test passes.
- **X5.** A paced run and the playground in a browser on the Windows machine, judged legible and responsive without
  emulation.

X1 to X4 run unattended in WSL2. X5 needs a person and a browser, so Gordon runs it.

### Commands

```sh
cargo xtask build-ge-demo-image --arch x64 --save
cd target/ge-demo-image-x64 && sha256sum -c ge-demo-<commit>-linux-x64.image.tar.gz.sha256
docker image rm ge-demo:<commit>-amd64 && docker builder prune -f
docker load < ge-demo-<commit>-linux-x64.image.tar.gz
mkdir -p out && docker run --rm --init --shm-size=2g -v "$PWD/out:/out" ge-demo:<commit>-amd64 stories --fast
grep -c invariant out/*/logs/events.jsonl
cargo xtask build-ge-demo-image --arch arm64
```

### Condensed version for Gordon (X5)

Run these in the WSL2 shell, then open the URL in the Windows browser.

````text
1. Paced run:
```
docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 ge-demo:<commit>-amd64 stories --presets hub-browser
```
Open http://127.0.0.1:6080/vnc.html?autoconnect=true&resize=scale&reconnect=true
Expect: a countdown, then captions and windows you can follow, with no lag. Note anything illegible.
Stop with Ctrl-C.
2. Playground, terminal and browser editor:
```
docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 ge-demo:<commit>-amd64 play hub-browser
```
Open the same URL. Click the terminal, type `ls`, press Enter. Click the browser editor and type a few characters.
Use Control, not Command. Stop with Ctrl-C.
3. Playground, VS Code:
```
docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 ge-demo:<commit>-amd64 play hub-vscode-host
```
Open the URL. Click into VS Code and type a few characters. Stop with Ctrl-C.
Paste back: what you saw, how responsive it felt, and anything that failed.
````

### Results

Run on 2026-12-07 in WSL2 (Ubuntu 24.04.1, Docker Engine 29.10.1, `linux/amd64`), image `ge-demo:70f4abfed-amd64`.
The arm64 baseline from plan 5.5 is a tarball of 1.29 GiB and `stories --fast` in 2m45s.

| step | command | expected | actual | duration | pass/fail | owner plan if fail |
|---|---|---|---|---|---|---|
| X1 | `stories --fast` in the built image | three `pass` lines, exit 0 | three `pass` lines (`hub-vscode-clone 2m41s`, `hub-browser 1m00s`, `vscode-share 45s`), exit 0; an earlier identical run: 1m56s, 55s, 50s | 4m25s (earlier 3m41s) | pass | |
| invariants (X1) | `grep -c invariant out/*/logs/events.jsonl` | `0` | 0, 0, 0 | | pass | |
| tarball size | `ls -l` | below 1.9 GiB | 1,384,996,060 bytes (1.29 GiB) | | pass | |
| checksum | `sha256sum -c` and `shasum -a 256 -c` | `OK` | `OK` for both | | pass | |
| X2 | `stories --fast` after `docker image rm`, `docker builder prune -f` and `docker load` | three `pass` lines, exit 0 | three `pass` lines (1m59s, 54s, 45s), exit 0; load took 29 s | 3m38s | pass | |
| invariants (X2) | `grep -c invariant out/*/logs/events.jsonl` | `0` | 0, 0, 0 | | pass | |
| X3 | the printed run command, then `curl` of the viewer URL and `docker stop` | HTTP 200; stop in under 1 s | HTTP 200 after 1.2 s from WSL and in 12 ms from Windows `curl.exe`; `docker stop` 0.69 s; no container left | | pass | |
| X4 | `cargo xtask build-ge-demo-image --arch arm64` on this amd64 server | fails, naming both architectures | exit 1: `--arch arm64 needs a Docker server of linux/arm64, but the server is linux/amd64 ...`; 343 of 343 xtask tests pass | | pass | |
| X5 | paced run and playground in the Windows browser | legible, responsive | owner step, not run | | | |

Against the arm64 baseline the total differs by a factor of 1.3 to 1.6, not more than two. `hub-vscode-clone` alone took
about twice as long (1m56s to 2m41s against about 1m); it is recorded, not diagnosed. On native Linux and WSL2 the copy of
the logs to a bind-mounted `/out` needs `chmod a+rwx out` first (the container's user has ID 1001); without it the
stories still pass and `out` stays empty. The Docker guide says so.
