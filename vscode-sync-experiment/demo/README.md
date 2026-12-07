# The git-epochs demo and playground

Colleagues who want to run the demo, not develop it, start with [Getting started](GETTING-STARTED.md).

A scripted, repeatable demonstration of git epochs for a screen recording, and a playground you can drive by hand. It
opens real windows (browsers, VS Code) on one monitor, runs a real hub and real `q2 preview` processes, and watches
what happens. Plan: `claude-notes/plans/git-epochs/ge-19-demo.md`.

The content is a fictional journal issue, *Journal of Theoretical Mycodynamics* (vol. 17, issue 3). Myra Celia (the host)
owns the R paper; Maurice Morel (the guest) owns the Python paper. Both papers have live chunks, so a branch switch
re-executes real code.

## Requirements

macOS only (nothing promises other platforms).

- **R**, **rv**, and **uv**. The launcher checks for them and prints the exact install advice when one is missing:
  `brew install --cask r`, the rv install script from <https://a2-ai.github.io/rv-docs/>, and `brew install uv`. It runs
  `rv sync` and `uv sync` itself, and keeps `rv/library` and `.venv` across resets.
- **`q2`**: the demo uses `target/debug/q2` (`cargo build --bin q2`) or the file named by `Q2_BINARY`, and puts that
  binary's directory on `PATH` itself, so `q2` does not need to be on your `PATH`.
- **Node 24** (`.nvmrc`) and `npm install` from the repository root.
- **VS Code**, downloaded by the existing VS Code end-to-end tests into `vscode-sync-experiment/.vscode-test`. Run
  `npm run test:e2e -w quarto-hub-vscode` once, or copy the cache from another worktree.
- The built extension and the `ts-packages` outputs it imports (`npm run build -w quarto-hub-vscode`).

### The rebuild chain

`q2 preview` embeds its client and WASM, so Rust changes do not reach the demo until you rebuild them:

```bash
cd hub-client && npm run build:wasm
cd .. && cargo xtask build-q2-preview-spa
cargo xtask build-hub-client-embed
cargo build --bin q2
```

## Launching

From the repository root:

```bash
npm run demo -w quarto-hub-vscode -- --preset <preset> [options]
```

| Preset | What it shows |
|---|---|
| `hub-browser` (default) | Myra edits in a browser on a tracking hub; Maurice joins from his own terminal with the join string her `--share` hub prints, and follows in another browser. The full story: edit, commit, switch branch, reset, rebase with a conflict. |
| `hub-vscode-host` | Myra edits in an editor-only VS Code window on the hub's own folder; Maurice joins with her join string, as in `hub-browser`, and follows in a browser. |
| `hub-vscode-clone` | Myra uses a browser on a `--share` hub; Maurice has his own VS Code clone with its own terminal, and joins by pasting her join string into the Join Session command. |
| `vscode-share` | A standalone `q2 hub` with no git tracking: Myra shares from VS Code (the dialog is on camera), and Maurice joins with the copied command. (Formerly `hubless`.) |

In `hub-browser`, `hub-vscode-host` and `hub-vscode-clone` the hub runs with `--share`, so Myra and Maurice are on
different machines as far as the demo is concerned: Myra reads the `q2 preview --join q2preview…` string the hub
printed, and Maurice uses it. Everything between them crosses an encrypted iroh tunnel (on one laptop it is a direct
connection, so the demo shows no relay or NAT traversal). In `hub-browser` and `hub-vscode-host` Maurice pastes the
string into his own terminal, and his browser opens his local proxy, not her hub's URL. In `hub-vscode-clone` he pastes
it into VS Code's Join Session command: the extension starts that proxy, and his clone attaches to her session through
it (it needs `quartoHub.q2Path` to point at the `q2` under test, which the demo sets). In `vscode-share` both sides
already connect to a standalone server, which has no `--share`.

Without `--play` the demo starts in **free play**: the windows open, the hub runs, and you type in the terminal window
as Myra (or Maurice, in the presets that have his terminal). With `--play` it runs the preset's **scripted story**.

### Options

| Option | Meaning |
|---|---|
| `--play` | Run the scripted story instead of free play. When the story ends, the windows stay up for free play (unless you pass `--exit`). While a paced story plays, click the host terminal and press Ctrl-] to leave the story at the end of the current step; every window stays open for free play. Ctrl-] does nothing with `--exit` or `--fast`. |
| `--pace auto\|key` | `auto` waits a dwell after each beat; `key` waits for a key press in the host terminal. Default `auto`. |
| `--dwell <ms>` | The dwell of `auto` (default 2500). |
| `--captions inline\|strip\|both\|off` | Where the story's narration captions go (default `inline`, in italics in the terminal). |
| `--narration inline\|strip\|both\|off` | Where the observer's one-line descriptions of what the hub did go (default `strip`). Warnings ignore `off`. |
| `--fast` | No pacing, no typing delay, no captions; runs every check, quickly. It implies `--play`. Every window is still shown. |
| `--headless` | Do not show the browser windows (the editors and the terminals). For unattended runs; the tests always use it. Combine with `--fast` for the quickest unattended run. VS Code windows cannot be hidden. |
| `--exit` | End the run when the story ends, instead of staying up for free play until Ctrl-C. The exit code is 0, or 1 if a step failed. Use it to run stories one after another. |
| `--linger <ms>` | With `--exit`: how long to leave the windows up before ending (default 5000). `--fast` never lingers. |
| `--timeout <seconds>` | End the run this many seconds after the first editor window (browser or VS Code) is created, whatever the story is doing: it records a `timeout` event, tears down as usual, and exits 0. Setup time before the window does not count. Use it to repeat a short boot-and-look cycle; a story cut off this way logs a failed step, so judge such runs by what the check you care about recorded, not by the story's result. |
| `--seed <n>` | Seed of the typing tempo (default 1). One seed gives the same rhythm every run. |
| `--screen <n>` | The monitor to place windows on (default 0, the main one). An index past the last screen is an error. |
| `--display <WxH>` | Simulate a display of this full size (for example `1440x900`) instead of reading the screen. Windows fill its visible frame, which is the display less a 30-point menu bar; the Dock is not subtracted, so the visible height is slightly overstated compared with a real screen. A display below 1440 by 900, real or simulated, prints a warning and still runs; `demo:all` warns once per story. A larger display scales everything up. Each run's rectangles are in the `layout` event of `logs/events.jsonl`. |
| `--root <dir>` | The demo root (default a fresh temporary directory). |

To run several stories one after another with no Ctrl-C, use `demo:all`. It plays each story in its own launcher process
with `--play --exit`, in the order hub-vscode-clone, hub-browser, vscode-share, and ends with a summary of each story and
the total time:

```bash
npm run demo:all -w quarto-hub-vscode                                    # the three stories, paced
npm run demo:all -w quarto-hub-vscode -- --fast                          # the same, quick, with every window shown
npm run demo:all -w quarto-hub-vscode -- --fast --headless                # quick and unattended: no browser windows
npm run demo:all -w quarto-hub-vscode -- --presets vscode-share,hub-browser   # another list or order
```

| Option | Meaning |
|---|---|
| `--presets a,b,c` | The stories to play, in order (default `hub-vscode-clone,hub-browser,vscode-share`). Any preset works, including `hub-vscode-host`. |
| `--keep-going` | Play the remaining stories after one fails. By default the first failure stops the list. |
| `--root <dir>` | A parent directory: each story gets `<dir>/<preset>`. |

Every other option (`--fast`, `--headless`, `--dwell`, `--linger`, `--seed`, `--screen`, `--display`, and so on) goes to each launcher run. Ctrl-C stops
the story that is running and the rest of the list. The exit code is 0 when every story passed, and 1 otherwise.

The typed commands and the editor text appear the way a person types them (`demo/src/typing.ts`, seeded by `--seed`):
a base of 40 ms per character; longer pauses at the start of a word and after `&&`, `|`, or `;`; alternating-hand keys
and common letter pairs faster, same-finger repeats slower; capitals, digits, and symbols slower; speed that drifts from
word to word; an occasional hesitation. A long token (24 or more characters, such as a URL or a project id) is pasted
at once after a pause, and a command the story says was copied is pasted whole. Very occasionally (at most once per
command) a key lands next to the right one; the typist keeps going for a letter or two, notices, backspaces, and
retypes. `--fast` turns all of this off, and `--headless` is separate: it only hides the browser windows.

## Running from the bundle

Colleagues without a checkout run the demo from a prebuilt macOS bundle (`ge-demo-<commit>-darwin-arm64.tar.gz`) with
`./run-demo.sh`. Its instructions are in [`bundle/README.md`](bundle/README.md): download and verify, `--check`,
`--bootstrap`, `stories`, `play`, resetting, and troubleshooting. Build a bundle from a checkout with
`cargo xtask build-ge-demo-bundle` (add `--skip-build` to reuse the existing release `q2`); the command prints the
release steps.

## Free play and reset

Type any `git` command in the host terminal; the hub follows and the observer narrates what it did. Invariant checks run
continuously and show a red warning in the strip if one breaks: a conflict marker in a doc; the hub's disk differing
from the doc its pointer names once the doc has held still for 8 seconds (the hub writes to disk every 5 seconds); a
clone on another branch whose disk was rewritten.

To restore the starting state, type `reset` and Enter in the shell that runs `npm run demo`. The launcher stops the hub
(and the standalone hub in `vscode-share`), rebuilds the journal and the clone, starts a fresh hub with a new project id, and
points the open windows at it. The windows and terminals stay open.

## The event log, for agents

Everything the demo does and sees is appended to `<root>/logs/events.jsonl`, one JSON object per line:

```json
{"time":"2026-11-19T18:53:03.310Z","source":"observer","kind":"decision:moved-forward","summary":"The hub moved forward without swapping (...).","details":{}}
```

`source` is `story` (`pass` or `fail` per step), `terminal` (the commands typed), `observer` (what the hub did),
`invariant` (a violated check, with the first difference in `details`), or `demo` (reset and similar). A failed story
step stops the run and writes each terminal's last lines. An agent can follow the log with `tail -f` and judge a run by
the `pass` lines and the absence of `invariant` lines.

## Tests

```bash
npm run test -w quarto-hub-vscode        # unit tests, including demo/tests/unit
npm run test:demo -w quarto-hub-vscode   # end-to-end tests E1 to E8 (real windows; about 4 minutes)
```

`test:demo` is not part of CI or `cargo xtask verify`: it needs R, rv, uv, VS Code, and a display.
