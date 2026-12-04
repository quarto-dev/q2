# hub-client

React/TypeScript collaborative editor: `src/components/` (Editor, FileSidebar, tabs), `src/services/` (Automerge sync, presence, storage), `src/hooks/`. Scripts (dev server, preflight, local production mode, mobile testing) are documented in [README.md](README.md).

- Run `npm install` from the **repo root**, never from here: dependencies are hoisted to the root `node_modules/`. The Node major is pinned (`.nvmrc`, `engines.node`, enforced by `engine-strict`); select it with a version manager such as fnm, not Homebrew's `node` (see `claude-notes/instructions/node-version.md`).
- For local production mode, build with `npm run build:local-prod`, not `build:all`: it points the client at the local hub instead of the public `wss://sync.automerge.org`.
- `npm run lint:css` enforces `design-system.md` (it also runs in `cargo xtask verify`).

## Commits: the changelog

Every commit that changes `hub-client/` needs an entry in `changelog.md`, which the About tab renders. The entry needs the commit hash, so use two commits: first the change, then the changelog entry under today's date header (create it if needed):

```
### YYYY-MM-DD

- [`<short-hash>`](https://github.com/quarto-dev/q2/commits/<short-hash>): One-sentence description
```

The changelog is parsed as qmd: a stray `~ _ ^ $` breaks `changelogRender.wasm.test.ts`, so run `npm run test:wasm` before committing it.
