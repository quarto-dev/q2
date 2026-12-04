# hub-client

A React/TypeScript web application for collaborative editing of Quarto projects. Uses Automerge for real-time sync and the WASM build of `wasm-qmd-parser` for live preview rendering.

**Key directories:**
- `src/components/` - React components (Editor, FileSidebar, tabs, etc.)
- `src/services/` - Services for Automerge sync, presence, storage
- `src/hooks/` - React hooks for presence, scroll sync, etc.

**Development:**

This project uses npm workspaces. Always run `npm install` from the **repo root**, not from hub-client:

```bash
# From repo root - install all workspace dependencies
npm install

# Run dev server (from hub-client directory)
cd hub-client
npm run dev        # Start dev server with HMR
npm run dev:fresh  # Clear cache and start fresh
npm run build      # Production build

# Local production mode (mirrors production setup)
npm run local-prod # Run hub + static server with proxy (requires built client)
```

**Important:** Never run `npm install` from hub-client directly - dependencies are hoisted to the root `node_modules/`.

**Node version is pinned** (`.nvmrc` + `engines.node`, currently Node 24, same as CI). `npm install`/`npm ci` refuse other majors (`engine-strict` in `.npmrc`) and `cargo xtask verify` checks the Node on `PATH` before anything else. Use a version manager (fnm/mise/nvm) so `.nvmrc` selects it — do not rely on Homebrew's `node`, which `brew upgrade` relinks to the newest major. Setup and rationale: `claude-notes/instructions/node-version.md`.

**Local production mode:**

`npm run local-prod` runs a setup that mirrors the production deployment:
- Starts the `hub` binary (port 3001) with `--allow-insecure-auth` for local dev
- Serves the built hub-client (port 8080) with a Node.js proxy that forwards `/auth` and `/ws` to the hub
- Uses the same cache headers as production (`/assets/` immutable, `/` no-cache)

This helps catch reverse proxy configuration issues, WebSocket routing problems, and cache header behavior early. Before running:
1. Build the hub binary: `cargo build --bin hub` (or `--release`)
2. Build the client with local sync server: `cd hub-client && npm run build:local-prod`

Open `http://127.0.0.1:8080` in your browser. Data is stored in `.local-prod-data/` (gitignored). Ctrl-C shuts down both processes gracefully.

**Important:** Use `npm run build:local-prod` instead of `npm run build:all` for local-prod mode. This sets `VITE_DEFAULT_SYNC_SERVER=ws://127.0.0.1:8080/ws` so the client connects to your local hub instead of the public `wss://sync.automerge.org`.

**Local production with nginx:**

For testing the actual nginx configuration and headers:
```bash
# Prerequisites: local nginx installation (brew install nginx)
cd hub-client
npm run local-prod:nginx
```

This runs your local nginx with the hub binary on the host. Useful for validating nginx configs, gzip compression, security headers before deploying.

**Differences from production:**
- HTTP instead of HTTPS (no TLS)
- No OIDC authentication (uses `--allow-insecure-auth`)
- `local-prod`: Node.js proxy instead of nginx (faster, recommended for daily dev)
- `local-prod:nginx`: local nginx + hub on host (production has both but with TLS)
- Single-machine setup (production uses separate EC2 + EBS + S3)

## Commits: the changelog

**IMPORTANT**: When making commits that include changes to `hub-client/`, you MUST also update `hub-client/changelog.md`.

**Two-commit workflow** (required because the changelog entry needs the commit hash):
1. **First commit**: Make your hub-client changes and commit them
2. **Second commit**: Update `hub-client/changelog.md` with the hash from step 1

Entries are grouped by date under level-three headers. Add your entry under today's date header (create it if needed):
```
### YYYY-MM-DD

- [`<short-hash>`](https://github.com/quarto-dev/q2/commits/<short-hash>): One-sentence description
```

Example:
```
### 2026-01-10

- [`e6f742c`](https://github.com/quarto-dev/q2/commits/e6f742c): Refactor navigation to VS Code-style collapsible sidebar
```

The changelog is rendered in the About section of the hub-client UI.
