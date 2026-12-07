# git-epochs demo bundle

A scripted demonstration of git epochs (and a playground you can drive by hand) that runs from one downloaded
directory. It opens real windows on your Mac: browsers, VS Code, and a terminal. It starts a real hub and real
`q2 preview` processes. Two fictional journal authors, Myra and Maurice, edit one paper together; you watch edits,
commits, branch switches, a reset, and a rebase with a conflict.

The bundle holds a release `q2` (`bin/q2`), the demo sources (`repo/`), and `run-demo.sh`. Everything the demo
downloads or writes stays inside this directory.

## Requirements

- An **Apple Silicon Mac** (arm64). An Intel Mac is unsupported.
- The macOS version the bundle was tested on: macOS 27 (Darwin 27). Earlier versions are untested.
- **Homebrew** (<https://brew.sh>). `run-demo.sh` installs Node, uv, and R through it, and never installs Homebrew
  for you.
- A display of at least **1440 by 900**. A smaller display still runs (everything scales down), and prints a warning.
- Unlocked screen and a free console: see [Cautions](#cautions).

## Download and verify

Download the tarball and its `.sha256` from the release, then check the download:

```sh
shasum -a 256 -c ge-demo-<commit>-darwin-arm64.tar.gz.sha256
```

The line should end in `OK`. If the release also has a `.minisig` file, you can prove who published it with
`minisign -Vm ge-demo-<commit>-darwin-arm64.tar.gz -P <public key>`; the release notes give the key.

Extract it and clear macOS's quarantine mark. The bundle is neither signed nor notarized, so Gatekeeper blocks
`bin/q2` from a browser download until you do:

```sh
tar xzf ge-demo-<commit>-darwin-arm64.tar.gz
cd ge-demo-<commit>-darwin-arm64
xattr -dr com.apple.quarantine .
```

Extracting with `tar` in Terminal sets no quarantine mark, so the `xattr` step is then a harmless no-op. Double-clicking
the tarball in Finder does set it.

## Run it

```sh
./run-demo.sh --check       # report what is installed and what is missing; changes nothing
./run-demo.sh --bootstrap   # install what is missing, asking before each step
./run-demo.sh               # play every story, one after another (about 9 minutes)
```

`--check` prints one line per prerequisite with the command that fixes it, then the display size. `--bootstrap`
shows each install, its network use, and asks `Run it? [y/N]` before doing it. Add `--yes` to answer yes to every
prompt (required when stdin is not a terminal). Answer no to anything you prefer to install yourself.

The commands:

| Command | What it does |
|---|---|
| `./run-demo.sh stories` | The paced story of each preset in turn: `hub-vscode-clone`, `hub-browser`, `vscode-share`. Same as no arguments. |
| `./run-demo.sh stories --fast` | The same checks with no pacing, captions, or typing delay (a few minutes). |
| `./run-demo.sh stories --presets hub-browser` | Only the presets you name, comma separated. |
| `./run-demo.sh play hub-browser` | **Playground**: start one preset and type in its terminal yourself. Also `hub-vscode-host`, `hub-vscode-clone`, and `vscode-share`. Ctrl-C ends it. |
| `--screen N` (with `stories` or `play`) | Put the windows on monitor `N` (default 0, the main one). An index past the last monitor is an error. |
| `--display WxH` | Pretend the display has that size, to see how the layout scales. |
| `--cleanup` | List demo processes left running from this bundle and, after a yes, stop them. |

`./run-demo.sh --help` lists every option.

## What needs the network

Nothing runs without a network the first time. After the bootstrap, the stories run with the caches warm; offline
behavior is described last. Figures come from a measured first run on a home network (plan 1.4's findings).

| What | When | Size | From |
|---|---|---|---|
| Node, uv, R | `--bootstrap`, only if missing | about 60, 20, and 100 MB | Homebrew |
| rv | `--bootstrap`, only if missing | a few MB | the rv installer script (a2-ai.github.io), into `~/.local/bin` |
| npm packages | `--bootstrap` | about 170 MB down | registry.npmjs.org |
| Chromium for the demo's browsers | `--bootstrap` | about 300 MB down, 600 MB on disk | Playwright's download hosts |
| VS Code | `--bootstrap` | about 140 MB down, 400 MB on disk | VS Code's CDN |
| Python packages (the journal's `.venv`) | first run of a story | about 80 MB down, 340 MB on disk | files.pythonhosted.org |
| R packages (`rv/library`) | first run of a story | about 30 MB down | Posit Package Manager |

Plan on **roughly 700 MB down and 2 GB on disk**, and ten minutes or more for the whole first run on a typical
connection. The package caches live in the bundle (`cache/`), so a second run of the same bundle downloads none of this.

Besides downloads, a story with a shared hub (`hub-browser`, `hub-vscode-host`, `hub-vscode-clone`) contacts the
iroh relay and discovery hosts (`dns.iroh.link` and the `*.relay.n0.iroh.link` relays) even though both authors run on
your Mac; the connection itself is direct. VS Code phones home on every launch (its CDN and the marketplace host).
With the network off and the caches warm, the stories still passed in the measured runs: the discovery publish retries
and logs warnings (look for `Failed to publish to pkarr` in `hub.log`) and does not stop the story.

### First run fails with a network error

The download steps honor `HTTPS_PROXY`, `HTTP_PROXY`, and `NO_PROXY`: set them in the shell before
`./run-demo.sh --bootstrap`. **The VS Code download ignores the proxy variables**, so behind a corporate proxy that
step can fail or hang while the others work. If it does, turn the VPN off for the VS Code step, or download VS Code
yourself and unpack it into `repo/vscode-sync-experiment/.vscode-test/` (the folder `--check` names). Then run `./run-demo.sh --bootstrap` again: it only repeats
what `--check` reports as missing.

## Stop and reset

- **Stop** a story or the playground with Ctrl-C in the terminal that started it. The demo closes its windows and
  processes. If a run was killed and left processes behind, run `./run-demo.sh --cleanup`.
- **Reset** by removing what a run leaves in the bundle. `state/` holds each preset's data, logs, `rv/library`, and
  `.venv`. `cache/` holds the uv and rv package caches. Remove either, or both, and the next run rebuilds it:

  ```sh
  rm -rf state cache
  ```

  Add `browsers` to download Chromium again.
- A hand-started run outside the launcher (for example `npm run demo` from `repo/`) leaves a `/tmp/ge19-demo-*`
  directory each time; remove those whenever you like: `rm -rf /tmp/ge19-demo-*`.

## Cautions

- **Unlock the Mac and stay on the console while a story runs.** The windows are real. The VS Code window is always
  visible, and a locked screen or a display sleep breaks the story. The launcher keeps the Mac awake while it runs
  (`caffeinate`). Do not click inside the demo's windows during a paced story.
- **One run at a time.** The launcher refuses a second run from the same bundle (it prints the pid that holds the
  lock). Stop the first run, or use `--cleanup`.
- **Moving the bundle directory is safe, but remove `state` first if you can.** After a bootstrap and a run, a
  measured move left `./run-demo.sh --check` green and a `--fast` story passing. The Python virtual environment under
  `state/` keeps its old absolute path in its `activate` script, which the demo does not use. Removing `state` before
  a move (`rm -rf state`) avoids any doubt; the next run rebuilds it.

## What does not work from the bundle

- `q2 mcp` and `q2 docs`. The release `q2` in `bin/` embeds placeholders for those two features, so they fail with a
  message that names the missing build step. The demo uses neither.
- Running two bundles, or two runs of one bundle, at the same time.

## Where the logs are, and when it fails

Each preset keeps its logs in `state/<preset>/logs/`: `events.jsonl` (every step the demo took and what it observed,
including `layout` and any `invariant` failures) and `hub.log` (the hub's own output). The launcher prints the
`events.jsonl` paths when a run ends. A run passes when each story ends with its `pass <preset>` line, the exit code is
0, and `grep -c invariant state/<preset>/logs/events.jsonl` prints `0`.

When something fails:

1. Run `./run-demo.sh --check`. A `MISSING` line names the fix.
2. Run `./run-demo.sh --cleanup` if a window or process from an earlier run is still up.
3. Run the failing preset with `./run-demo.sh play <preset>` and read `state/<preset>/logs/`.
4. If it still fails, send the output of `--check`, the failing story's output, and the `events.jsonl` to whoever gave
   you the bundle.
