# Run the git epochs demo from the macOS bundle

This guide covers the macOS bundle. [Getting started](https://github.com/quarto-dev/q2/blob/feature/git-epochs/vscode-sync-experiment/demo/GETTING-STARTED.md)
explains what the demo shows and how the bundle differs from the Docker image.

The bundle opens real windows on your Mac: browsers, VS Code, and a terminal. It starts a real hub and real
`q2 preview` processes. It holds a release `q2` (`bin/q2`), the demo sources (`repo/`), and `run-demo.sh`. Everything
the demo downloads or writes stays inside this directory.

## Before you start

You need:

- An **Apple Silicon Mac** (arm64). Intel Macs are unsupported.
- **macOS 27** (Darwin 27), the version the bundle was tested on. Earlier versions are untested.
- **Homebrew** (<https://brew.sh>). The launcher installs Node, uv, and R through it, and never installs Homebrew
  for you.
- A display of at least **1440 by 900**. A smaller display works (the layout scales down) and prints a warning.
- About **700 MB of downloads and 2 GB of free disk** for the first run (details in [Network and disk](#network-and-disk)).
- Ten minutes or more for the first run. Later runs are faster because the caches are warm.

While a story plays, the demo controls your screen, so plan to leave the Mac alone. See
[While a story runs](#while-a-story-runs).

## 1. Get the bundle

The bundle is one tarball, `ge-demo-<commit>-darwin-arm64.tar.gz`, with a checksum file next to it,
`ge-demo-<commit>-darwin-arm64.tar.gz.sha256`. `<commit>` is the commit the bundle was built from. You can get the two
files from a CI run or from a release.

### From a CI run (an Actions artifact)

CI builds the bundle in the `ge-demo-bundle` job of the **VS Code extension e2e** workflow and uploads it as an artifact
named `ge-demo-bundle`. You need a GitHub account that can read the repository. Artifacts expire after a retention
period (the run page shows the date), so use a recent run.

With the GitHub CLI (`gh auth login` once if you have not used it before):

```sh
mkdir ge-demo-download && cd ge-demo-download
gh run download <run-id> -R quarto-dev/q2 -n ge-demo-bundle
```

`<run-id>` is the number at the end of the run's URL. The command writes the tarball, the `.sha256` file, and
`RELEASE-NOTES.md` into the current directory.

In a browser, open the run's page on GitHub, scroll to **Artifacts**, and click `ge-demo-bundle`. GitHub delivers a zip
file. Unzip it (Safari may do this for you), and you get the same three files.

### From a release

If someone gave you a release link, download the tarball and the `.sha256` file from the release page into one folder.
If the release also has a `.minisig` file, you can check who published it:

```sh
minisign -Vm ge-demo-<commit>-darwin-arm64.tar.gz -P <public key>
```

The release notes give the public key.

## 2. Verify and unpack

In the folder that holds the downloaded files, check the tarball against its checksum:

```sh
shasum -a 256 -c ge-demo-<commit>-darwin-arm64.tar.gz.sha256
```

The line must end in `OK`. If it does not, download the files again.

Then unpack the tarball and clear macOS's quarantine mark:

```sh
tar xzf ge-demo-<commit>-darwin-arm64.tar.gz
cd ge-demo-<commit>-darwin-arm64
xattr -dr com.apple.quarantine .
```

The bundle is neither signed nor notarized, so Gatekeeper blocks `bin/q2` when the files came from a browser download
and still carry the mark. The `xattr` command removes it. Unpacking with `tar` in Terminal sets no mark, so there the
command does nothing and does no harm. Opening the tarball by double-clicking in Finder does set the mark.

Run everything below from inside the unpacked `ge-demo-<commit>-darwin-arm64` directory.

## 3. Prepare your Mac

Check what is installed:

```sh
./run-demo.sh --check
```

`--check` changes nothing. It prints one line for each prerequisite, with the command that fixes anything marked
`MISSING`, and then the size of your display.

Install what is missing:

```sh
./run-demo.sh --bootstrap
```

`--bootstrap` shows each install step and the network use it involves, and asks `Run it? [y/N]` before it does the step.
Answer `n` to anything you prefer to install yourself. Add `--yes` to answer yes to every prompt (you need it when stdin
is not a terminal). You can run `--bootstrap` again at any time: it repeats only what `--check` reports as missing.

## 4. Run the demo

```sh
./run-demo.sh
```

With no arguments, the launcher plays every story, one after another, paced for a human viewer: captions, typing delays,
and pauses. The whole sequence takes about 9 minutes once everything is installed. Each story ends with a line
`pass <preset>`, and the launcher exits with status 0 when all of them pass.

The stories play in this order:

1. `hub-vscode-clone`: Myra runs a hub on her journal in a browser. Maurice works in VS Code on his own clone of the
   repository. You watch edits reach the other author, a commit and push, and branch switches on both sides.
2. `hub-browser`: both authors work in browsers on one hub, through commits, branch switches, a reset, and a rebase with a
   conflict.
3. `vscode-share`: Myra and Maurice both use VS Code and share a session.

### All commands

| Command | What it does |
|---|---|
| `./run-demo.sh stories` | Plays the paced story of each preset in turn. The same as no arguments. |
| `./run-demo.sh stories --fast` | Runs the same checks with no pacing, captions, or typing delay (a few minutes). |
| `./run-demo.sh stories --presets hub-browser` | Plays only the presets you name, separated by commas. |
| `./run-demo.sh play hub-browser` | **Playground.** Starts one preset and leaves you to type in its terminal. The presets are `hub-browser`, `hub-vscode-host`, `hub-vscode-clone`, and `vscode-share`. Ctrl-C ends it. |
| `./run-demo.sh play hub-browser --story` | **Story, then playground.** Plays the preset's story, then leaves the windows open for you to type in. To leave the story early, click the terminal window, then press Ctrl-]: the story stops at the end of the current step, and the windows stay as they are. Not with `--fast`. Ctrl-C ends it. |
| `--screen N` (with `stories` or `play`) | Puts the windows on monitor `N` (default 0, the main one). An index past the last monitor is an error. |
| `--display WxH` | Pretends the display has that size, so you can see how the layout scales. |
| `--cleanup` | Lists demo processes that a run from this bundle left behind and, after you answer yes, stops them. |

`./run-demo.sh --help` lists every option.

## While a story runs

- **Unlock the Mac, stay on the console, and do not click in the demo's windows.** The windows are real, and the VS Code
  window is always visible. A locked screen or a sleeping display breaks the story. The launcher keeps the Mac awake
  while it runs (`caffeinate`).
- **Run one thing at a time.** The launcher refuses to start a second run from the same bundle and prints the process
  that holds the lock. Stop the first run, or use `--cleanup`. Running two bundles at once is also unsupported.
- **Stop with Ctrl-C** in the terminal that started the run. The demo closes its windows and processes. If a run was
  killed and left processes behind, run `./run-demo.sh --cleanup`.

## Network and disk

Nothing runs without a network the first time. After the bootstrap, the stories run from warm caches. The figures come
from a measured first run on a home network.

| What | When | Size | From |
|---|---|---|---|
| Node, uv, R | `--bootstrap`, only if missing | about 60, 20, and 100 MB | Homebrew |
| rv | `--bootstrap`, only if missing | a few MB | the rv installer script (a2-ai.github.io), into `~/.local/bin` |
| npm packages | `--bootstrap` | about 170 MB down | registry.npmjs.org |
| Chromium for the demo's browsers | `--bootstrap` | about 300 MB down, 600 MB on disk | Playwright's download hosts |
| VS Code | `--bootstrap` | about 140 MB down, 400 MB on disk | VS Code's CDN |
| Python packages (the journal's `.venv`) | first run of a story | about 80 MB down, 340 MB on disk | files.pythonhosted.org |
| R packages (`rv/library`) | first run of a story | about 30 MB down | Posit Package Manager |

In total, plan on **roughly 700 MB down and 2 GB on disk**. The package caches live in the bundle (`cache/`), so a
second run of the same bundle downloads none of this.

A story with a shared hub (`hub-browser`, `hub-vscode-host`, `hub-vscode-clone`) also contacts the iroh relay and
discovery hosts (`dns.iroh.link` and the `*.relay.n0.iroh.link` relays), even though both authors run on your Mac. The
connection between them is direct. VS Code phones home on every launch (its CDN and the marketplace host).

With the network off and the caches warm, the stories still passed in the measured runs. The discovery publish retries
and logs warnings (look for `Failed to publish to pkarr` in `hub.log`), and the story carries on.

### The first run fails with a network error

The download steps honor `HTTPS_PROXY`, `HTTP_PROXY`, and `NO_PROXY`. Set them in your shell before you run
`./run-demo.sh --bootstrap`. **The VS Code download ignores the proxy variables**, so behind a corporate proxy that
step can fail or hang while the others work. If it does, turn the VPN off for the VS Code step, or download VS Code
yourself and unpack it into `repo/vscode-sync-experiment/.vscode-test/` (the folder `--check` names). Then run
`./run-demo.sh --bootstrap` again.

## Reset, move, or remove the bundle

- **Reset** by deleting what runs leave in the bundle. `state/` holds each preset's data, logs, `rv/library`, and
  `.venv`. `cache/` holds the uv and rv package caches. Delete either or both, and the next run rebuilds them:

  ```sh
  rm -rf state cache
  ```

  Chromium lives in `browsers/`. Delete it too if you want to download Chromium again.
- **Move** the bundle directory freely, but delete `state` first to avoid any doubt. A measured move after a bootstrap
  and a run left `./run-demo.sh --check` green and a `--fast` story passing. The one thing that goes stale is the Python
  virtual environment under `state/`, which keeps its old absolute path in its `activate` script. The demo does not use
  that script, and the next run rebuilds `state/` anyway.
- **Remove** the demo by deleting the bundle directory. If you started the demo by hand outside the launcher (for
  example with `npm run demo` from `repo/`), each run also leaves a `/tmp/ge19-demo-*` directory. Delete them with
  `rm -rf /tmp/ge19-demo-*`.

## What does not work from the bundle

- `q2 mcp` and `q2 docs`. The release `q2` in `bin/` embeds placeholders for those two features, so they fail with a
  message that names the missing build step. The demo uses neither.
- Intel Macs, earlier macOS versions, Linux, and Windows.
- Running two bundles, or two runs of one bundle, at the same time.

## When something fails

Each preset keeps its logs in `state/<preset>/logs/`:

- `events.jsonl` records every step the demo took and what it observed, including the window layout and any
  `invariant` failures.
- `hub.log` is the hub's own output.

The launcher prints the paths of the `events.jsonl` files when a run ends. A run passed when each story printed its
`pass <preset>` line, the exit status is 0, and `grep -c invariant state/<preset>/logs/events.jsonl` prints `0`.

If a run fails:

1. Run `./run-demo.sh --check`. A `MISSING` line names the fix.
2. Run `./run-demo.sh --cleanup` if a window or process from an earlier run is still up.
3. Run the failing preset by hand with `./run-demo.sh play <preset>` and read `state/<preset>/logs/`.
4. If it still fails, send these to whoever gave you the bundle: the output of `--check`, the output of the failing
   story, and its `events.jsonl`. Include the commit from the tarball's name.
