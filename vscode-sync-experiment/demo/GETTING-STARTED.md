# Getting started with the git epochs demo

The git epochs demo shows how Quarto's collaborative editing keeps two authors' work consistent while they edit one
paper, commit, switch branches, reset, and rebase through a conflict. Two fictional journal authors, Myra and Maurice,
work on one issue of a journal. You watch their browsers, VS Code windows, and a terminal while the demo checks, at each
step, that both authors see the same document.

The demo has two modes. In the **stories** mode, a script plays each story at a watchable pace and prints a `pass` line
when the story ends. In the **playground** mode, you start one story's setup and type in its terminal yourself.

You can run the demo in two ways. Both run the same stories and the same playground.

|  | macOS bundle | Docker image |
|---|---|---|
| Who it is for | Anyone with an Apple Silicon Mac who wants native windows | Anyone who prefers a container, or who runs Linux or Windows |
| What you need | An Apple Silicon Mac, Homebrew, and about 2 GB of disk | An arm64 or x86_64 host (an Apple Silicon Mac, Linux, or Windows with WSL2), a container runtime, and a VM or machine with 4 CPUs and 6 GiB of memory |
| What you see | Real windows on your screen | One browser tab that shows a virtual desktop |
| What it cannot do | Run on Intel Macs, Linux, or Windows | Run under emulation: each architecture has its own image, and it runs only on that architecture |
| What it installs | Node, uv, and R through Homebrew, then packages and VS Code into the bundle's directory | Nothing: the image already holds everything |

## Choose a way to run it

- Choose the **macOS bundle** if you have an Apple Silicon Mac and want to see the demo in its real windows, for example to
  record your screen. The bundle needs your screen and keyboard while a story runs.
- Choose the **Docker image** if you want to keep the demo off your machine's package managers, if you run Linux or
  Windows (on Windows, through WSL2), or if you want to watch from a browser tab while you do other work. Pick the image
  that matches your processor: arm64 for Apple Silicon and arm64 Linux, x86_64 for Intel and AMD machines. The Docker
  image shows the desktop inside the tab, so you press Control, not Command, for shortcuts.

## Next step

Follow the guide for the way you chose:

- [Run the demo from the macOS bundle](bundle/README.md)
- [Run the demo from the Docker image](image/README.md)
