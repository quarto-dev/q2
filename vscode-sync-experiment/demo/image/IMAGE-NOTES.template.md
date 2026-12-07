## Docker image ({{arch_label}} hosts only)

Image of commit `{{commit}}` ({{built_at}}), VS Code {{vscode_version}}, Node {{node_major}}.
{{dirty_note}}

This image runs on **{{arch_label}} hosts only** ({{arch_hosts}}). Emulating one architecture on the other is too
slow, so each has its own image: {{other_label}} hosts use the {{other_label}} image from the same release.
The demo's windows appear in one browser tab.

Download `{{tarball}}` and its `.sha256` from the release `<tag>`, or pull the image from the registry (see below).

### Verify, load, and run

```sh
shasum -a 256 -c {{tarball}}.sha256
docker load < {{tarball}}
docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 {{image_tag}} stories
```

Open <http://127.0.0.1:6080/vnc.html?autoconnect=true&resize=scale&reconnect=true> in a browser. Stop the demo with
`docker stop` or Ctrl-C in the terminal that runs it.

Inside the desktop, press Control, not Command, for copy, paste, and the editors' shortcuts.

To keep the windows after a story, replace `stories` with `play hub-browser --story`. Click the terminal window, then press Ctrl-],
to leave the story early.

### Pulling from GHCR

The image is also published as `{{ref}}`. While the package is private, sign in first with a token that has the
`read:packages` scope:

```sh
docker login ghcr.io
docker pull {{ref}}
docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 {{ref}} stories
```

The Docker guide, `vscode-sync-experiment/demo/image/README.md` in the repository, covers requirements, the other run
modes, and troubleshooting.
