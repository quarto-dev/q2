# Quarto 2

[![Ask DeepWiki](https://deepwiki.com/badge.svg)](https://deepwiki.com/quarto-dev/q2)

Quarto 2 is the next version of [Quarto](https://quarto.org): a [full rewrite of the Quarto CLI in Rust](https://opensource.posit.co/blog/2026-04-06_whats-next-quarto-2/). This project is under active development; we expect a full official release by January 2027.

## Installing

### Homebrew (macos)

```sh
brew install quarto-dev/tap/q2
brew upgrade q2
```

### Linux and macos

```sh
curl -fsSL https://raw.githubusercontent.com/quarto-dev/q2/main/install.sh | bash
```

### Windows

```powershell
irm https://raw.githubusercontent.com/quarto-dev/q2/main/install.ps1 | iex
```

### PyPi (Python 3.9+)

```sh
pip install quarto2          # or: uv tool install quarto2 / pipx install quarto2
uvx --from quarto2 q2 --version   # one-off run, no install
```

## Nightly builds

We build nightly versions whenever `main` has changes no release has shipped.
`q2 --version` reports a version like so: `2.0.50-nightly.20261201`.
Nightlies are signed with the same key as
releases.

The installer downloads the release archive for your platform, verifies
its SHA-256 checksum **and** its Ed25519 signature ([minisign](https://jedisct1.github.io/minisign/),
required — `brew install minisign` / `apt install minisign`), and
installs `q2` to `~/.local/bin` (override with `--dest` or
`Q2_INSTALL_DIR`). The signing public key, pinned in `install.sh`:

```
RWR2A9ILpZX1kVF3Q6uk5TRus8FDM25H2F+KKKHEuqlxv+JJSLyPalvN
```

To verify a manually downloaded archive:

```sh
minisign -Vm q2-<version>-<platform>.tar.gz -P RWR2A9ILpZX1kVF3Q6uk5TRus8FDM25H2F+KKKHEuqlxv+JJSLyPalvN
```

The trusted comment should name exactly the file you downloaded.

### Linux and macos

```sh
curl -fsSL https://raw.githubusercontent.com/quarto-dev/q2/main/install.sh | bash -s -- --nightly
```

### Windows

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/quarto-dev/q2/main/install.ps1))) -Nightly
```

## MCP

`q2 mcp` (the Quarto Hub MCP server) additionally needs
[Node.js](https://nodejs.org) 24+ at runtime; release binaries come
with the MCP server and quarto-hub.com connection defaults built in, so
no further configuration is needed. Private hub operators should point
configure the MCP to point to their desired sync servers the `QUARTO_HUB_MCP_CLIENT_ID`,
`QUARTO_HUB_MCP_CLIENT_SECRET`, and `QUARTO_HUB_SERVER` environment
variables, which always win over the built-in defaults.

To register it with an MCP client, add an entry that launches `q2 mcp`
(run `q2 mcp --print-config` to print this snippet):

```json
{
  "mcpServers": {
    "quarto-hub": {
      "command": "q2",
      "args": ["mcp", "--server", "wss://your-hub/ws"]
    }
  }
}
```

## Building

Requires Rust nightly (edition 2024).

```bash
# Installs nodejs dependencies for the vite/WASM dependencies

npm install
# Build all Rust crates and binaries and test; build hub-client and its TS test suite
cargo xtask verify

# Just build everything instead (use --release for optimized binaries)
cargo xtask build-all

# Run tests (uses nextest)
cargo nextest run
```

## Contributing

Please use our [issues](https://github.com/quarto-dev/q2/issues) and [discussions](https://github.com/quarto-dev/q2/discussions) pages.

## Status

We don't expect breaking changes to come between now and an official 2.0 release, but note that Quarto 2 isn't fully backwards-compatible with Quarto 1. We're working on a migration guide, stay tuned!

## License

MIT - See [LICENSE](LICENSE) for details.
