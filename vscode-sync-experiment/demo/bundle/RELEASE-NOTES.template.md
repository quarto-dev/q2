# git-epochs demo bundle

Build of commit `{{commit}}` ({{built_at}}), VS Code {{vscode_version}}, Node {{node_major}}.
{{dirty_note}}

This bundle runs on **Apple Silicon (arm64) Macs only**.

## Install

Download `{{bundle}}.tar.gz` and its `.sha256` from the release `<tag>`, then:

```sh
tar xzf {{bundle}}.tar.gz
cd {{bundle}}
./run-demo.sh
```

## Verify the download

```sh
shasum -a 256 -c {{bundle}}.tar.gz.sha256
```

## Unsigned bundle

The bundle is neither signed nor notarized, so macOS quarantines the download.
Remove the quarantine attribute before the first run:

```sh
xattr -dr com.apple.quarantine {{bundle}}
```

## Optional: sign with a demo key

The sha256 above detects corruption only. To also prove who published the
bundle, sign the tarball with a separate demo key (not the repository's release
key):

```sh
minisign -G -p demo.pub -s demo.key
minisign -Sm {{bundle}}.tar.gz -s demo.key
```

Colleagues verify with the public key:

```sh
minisign -Vm {{bundle}}.tar.gz -P {{public_key}}
```
