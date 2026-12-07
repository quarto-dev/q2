# Run the git epochs demo from the Docker image

This guide covers the Docker image. [Getting started](../GETTING-STARTED.md) explains what the demo shows and how the
image differs from the macOS bundle.

The image holds a Linux desktop (a virtual display and a window manager), the demo, and everything the demo needs:
Node, R, Python, Chromium, VS Code, and a release `q2`. You run it with `docker run` and watch it in one browser tab.
The container downloads no packages at run time.

## Requirements

- An **arm64 or x86_64 host**. The image comes in two builds, `linux/arm64` and `linux/amd64`, and each runs only on its
  own architecture, because emulating one on the other is too slow for Electron. Choose the build that matches your
  machine: Apple Silicon Macs and arm64 Linux use arm64, and Intel and AMD machines (Windows through WSL2, and x86_64
  Linux) use x86_64.
- A container runtime with room to work. Give the runtime's VM **4 CPUs and 6 GiB of memory**. A run peaks at about
  2.5 GiB. Reserve 60 GB of disk for the image and its layers.
  - **macOS:** colima with the Docker CLI: `brew install colima docker`, then
    `colima start --cpu 4 --memory 8 --disk 60`. Docker Desktop also works, but it is proprietary software with its own
    license terms.
  - **Linux:** Docker Engine or Podman.
  - **Windows:** Docker Engine inside WSL2, or Podman Desktop. With WSL2, run every command in this guide in the WSL2
    shell, and keep the files in the WSL2 filesystem (for example `~/demo`), not under `/mnt/c`. To size the VM, put
    `processors=4` and `memory=8GB` under `[wsl2]` in `%UserProfile%\.wslconfig`, then run `wsl --shutdown`.

  Two combinations were tested: colima on an Apple Silicon Mac (arm64), and Docker Engine inside WSL2 on a Windows
  machine (x86_64). The other runtimes should work but are untested.
- A browser. Any current browser can show the noVNC viewer.

## Download and verify

Download the tarball for your architecture and its `.sha256` from the release, or pull the image from the registry (see
[Pull from the registry](#pull-from-the-registry)). The tarball's name ends in `linux-arm64.image.tar.gz` or
`linux-x64.image.tar.gz`. Check the download, then load it. These commands use the arm64 name; for x86_64, replace
`arm64` with `x64`:

```sh
shasum -a 256 -c ge-demo-<commit>-linux-arm64.image.tar.gz.sha256
docker load < ge-demo-<commit>-linux-arm64.image.tar.gz
```

The first command prints a line that ends in `OK`. (If your system has no `shasum`, use `sha256sum -c` with the same
argument.) The second prints `Loaded image: ge-demo:<commit>` for arm64 and `Loaded image: ge-demo:<commit>-amd64` for
x86_64. Use that name as `IMAGE` in the commands below.

### Pull from the registry

The image is also published as `ghcr.io/quarto-dev/git-epochs-demo:<commit>`. That one tag serves both architectures:
Docker pulls the build that matches your host. (Each build also has its own tag, `<commit>-arm64` and `<commit>-amd64`.)
While the package is private, sign in with a token that has the `read:packages` scope, then pull:

```sh
docker login ghcr.io
docker pull ghcr.io/quarto-dev/git-epochs-demo:<commit>
```

Use `ghcr.io/quarto-dev/git-epochs-demo:<commit>` as `IMAGE`.

## Run it

```sh
docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 IMAGE stories
```

Then open <http://127.0.0.1:6080/vnc.html?autoconnect=true&resize=scale&reconnect=true> in a browser. The tab shows the
virtual desktop, and the demo's windows appear in it.

A paced run waits up to 300 seconds for a viewer before it starts. When you open the tab, the demo counts down and
begins. A blank tab means the viewer has not connected yet: wait for the message in the terminal.

The commands:

| Command | What it does |
|---|---|
| `IMAGE stories` | The paced story of each preset in turn: `hub-vscode-clone`, `hub-browser`, `vscode-share`. Same as no command. |
| `IMAGE stories --fast` | The same checks with no pacing, captions, or typing delay, and no wait for a viewer. |
| `IMAGE stories --presets hub-browser` | Only the presets you name, comma separated. |
| `IMAGE play hub-browser` | **Playground**: start one preset and type in its terminal yourself. Also `hub-vscode-host`, `hub-vscode-clone`, and `vscode-share`. It runs until you stop the container. |
| `IMAGE play hub-browser --story` | **Story, then playground**: play the preset's story, then keep the windows for you to use. Like a paced `stories` run, it waits for a viewer first. To leave the story early, click the terminal window (the keys go to the window you clicked last), then press Ctrl-]: the story stops at the end of the current step, and the windows stay as they are. If your browser captures the key, turn on **Ctrl** in the noVNC toolbar and press `]`. Not with `--fast`. |
| `IMAGE shell` | The desktop and a shell. Add `-t` to `docker run`. |

Add `-e DISPLAY_SIZE=WxH` before `IMAGE` to change the virtual display. The default is **1920x1200**, which scales to fit
the tab and shows the most material. Use `-e DISPLAY_SIZE=1440x900` for a small tab or a crisper picture.

Inside the desktop, press **Control, not Command**, for copy, paste, and the editors' shortcuts. The desktop is Linux.

`docker run IMAGE --help` lists every option.

## What needs the network

Nothing downloads at run time: the image already holds Node, R, Python, Chromium, VS Code, and the demo's packages.
The stories that share a hub (`hub-browser`, `hub-vscode-host`, `hub-vscode-clone`) still contact the iroh relay and
discovery hosts (`dns.iroh.link` and the `*.relay.n0.iroh.link` relays), even though both authors run in the same
container. VS Code also contacts its CDN and marketplace host on launch. With the network off, the discovery publish
retries and logs warnings (look for `Failed to publish to pkarr` in `hub.log`). The macOS bundle's stories still passed offline;
the image's were not tested that way.

## Stop and reset

- **Stop** with Ctrl-C in the terminal that runs the container, or with `docker stop` from another terminal. Stopping
  takes under a second, and `--rm` removes the container.
- **Reset** by starting a new container: `--rm` discards all state, so every run starts clean.
- To get the logs out, mount a directory at `/out`. On Linux and WSL2, the container runs as a user (ID 1001) that
  cannot write to a directory you own, so make `out` writable first. colima on macOS did not need this.

  ```sh
  mkdir -p out
  chmod a+rwx out    # Linux and WSL2 only
  docker run --rm --init --shm-size=2g -v "$PWD/out:/out" IMAGE stories --fast
  ```

  When the demo ends, each preset's logs are copied to `out/<preset>/logs/`. Without the `chmod` on Linux or WSL2, the
  stories still pass, but the copy fails with `Permission denied` and `out` stays empty.

## Cautions

- **Publish the viewer port to localhost only.** The viewer has no password. Use `-p 127.0.0.1:6080:6080`, and never
  publish port 6080 on another interface.
- **One run at a time** on port 6080. Stop the first container, or publish a different host port.
- **A Mac that sleeps pauses the VM,** and a paced story stalls with it. Keep the Mac awake while a story runs.
- The noVNC clipboard panel and moving or resizing windows in the desktop are untested.

## Where the logs are, and when it fails

Each preset keeps its logs in `state/<preset>/logs/` inside the container: `events.jsonl` (every step the demo took and
what it observed, including any `invariant` failures) and `hub.log` (the hub's own output). With `-v "$PWD/out:/out"`,
they appear in `out/<preset>/logs/`. A run passes when each story ends with its `pass <preset>` line, the exit code is 0, and
`grep -c invariant out/*/logs/events.jsonl` prints `0` for each file.

When something fails:

1. **Out of memory, or the container exits at once:** the VM is too small. Give it 4 CPUs and 6 GiB (for WSL2, see
   [Requirements](#requirements)), and check that `--shm-size=2g` is present.
2. **The port is taken:** stop the other container, or publish another port, for example `-p 127.0.0.1:6081:6080`, and
   open that port.
3. **A story fails:** run the same preset with `IMAGE play <preset>`, and read the logs.
4. If it still fails, send the terminal output and the `events.jsonl` to whoever gave you the image.
