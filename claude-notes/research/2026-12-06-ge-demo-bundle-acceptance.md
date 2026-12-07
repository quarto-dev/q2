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

None yet.
