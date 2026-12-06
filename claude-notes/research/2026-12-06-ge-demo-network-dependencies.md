---
title: 'git-epochs demo: network dependencies'
date: 2026-12-06
description: 'What the git-epochs demo stories and the playground contact and download on a first run, a warm run, and an offline run.'
status: draft
---

Plan: [1.4 network dependency spike](../plans/2026-12-06-ge-demo-bundle-epic/01.4-network-dependency-spike.md), decision D11 of the
[demo bundle epic](../plans/2026-12-06-ge-demo-bundle.md). This note is report-only; no code changed.

## Questions and pass criteria

Written before any measurement. The note passes when each question has an answer for `hub-vscode-clone`, `hub-browser`,
`vscode-share`, and the playground (free play), with the method recorded.

1. **First-run downloads.** For a clean state, which hosts does each story contact, and how many bytes come down, for R
   packages (`rv sync`), Python packages (`uv sync`), chromium (Playwright), the VS Code download, and `npm ci`?
2. **Re-fetch and persistence.** On a second run, what is fetched again? Do `rv/library` and `.venv` survive between
   runs, given that they live under the demo root, which defaults to a fresh `/tmp/ge19-demo-*`?
3. **Share traffic.** What does a `--share` hub contact outbound (iroh relay or discovery servers), even when both peers
   run on one machine? A proxy does not see UDP, so the method must.
4. **Offline behavior.** After a warm run, with the network off, what fails in each story and in free play?

Pass criterion for each answer: a measurement, not a reading of the code. The `--root` behavior in the code is compared
with what was measured.

## Method

All runs used the debug `q2` from the integration worktree (`workspace-6`, built 2026-12-04; the other worktrees' binaries
lack `q2 preview --git`) and `demo/launch.mjs --preset <p> --fast --exit --root <dir>` from the demo checkout, on one
Apple Silicon Mac on a home network, with these controls:

- **Logging proxy.** A small forward proxy (CONNECT tunnels and plain HTTP, one JSON line per connection with host and
  bytes up and down), set through `HTTPS_PROXY`, `HTTP_PROXY`, and `NO_PROXY=127.0.0.1,localhost`. `npm`, `uv`, `rv`,
  Playwright's installer, VS Code's extension host, and the iroh code in `q2` (its HTTPS lookups) all honor it.
- **Isolated caches** for the cold runs: `UV_CACHE_DIR`, `RV_CACHE_DIR`, `PLAYWRIGHT_BROWSERS_PATH`, and
  `npm_config_cache` pointed at empty directories, and `.vscode-test` moved aside.
- **UDP and direct TCP.** A proxy cannot see these, so `lsof -nP -iUDP -iTCP -a -c q2` ran once a second and recorded
  every non-loopback socket of a `q2` process.
- **Offline.** A second proxy that refuses every connection (HTTP 502), with the caches and the root left in place. This
  is a proxy-level offline: it blocks everything that honors the proxy variables, but not direct sockets, so the iroh
  relay and UDP paths were not cut off. A true offline run (Wi-Fi off) is left to the owner.
- **Stories.** `--fast --exit` from a fresh root for the cold runs. The playground ran as `--headless --timeout 40 --exit`
  without `--play`, which ends it 40 seconds after the first editor window.

## Findings

### First-run downloads

| Component | Host (as the proxy saw it) | Down | Notes |
|---|---|---|---|
| Playwright chromium + headless shell + ffmpeg (`npx playwright install chromium`) | `storage.googleapis.com`, `cdn.playwright.dev`, `playwright.download.prss.microsoft.com` | 292 MB | 602 MB on disk |
| Python packages (`uv sync`, journal) | `files.pythonhosted.org` | 79 MB | `.venv` is 337 MB on disk |
| R packages (`rv sync`) | `rspm-sync.rstudio.com`, `packagemanager.posit.co` | 30 MB | `rv/library` is 36 MB on disk |
| `npm ci --ignore-scripts` (whole repository lockfile) | `registry.npmjs.org` | 166 MB | `node_modules` is 744 MB; the bundle's pruned subset (D6) is smaller and was not measured |
| VS Code 1.101.2 (`downloadAndUnzipVSCode`) | not logged | 139 MB | **bypasses the proxy variables**; the progress line says 139 MB, 398 MB on disk |

Total for a clean machine: about 706 MB down for the demo's own needs, plus Node, R, rv, and uv themselves.
`hub-browser` needs the first four; the VS Code stories add the VS Code row.

### Per story: first run (cold caches), warm run, offline

"Contacted" lists hosts seen by the proxy beyond the table above. "Direct" is what `lsof` saw outside the proxy.

| Story / run | Result | Contacted | Notes |
|---|---|---|---|
| `hub-browser`, cold | passed, 99 s | package hosts above; `dns.iroh.link` (3), the four `*.relay.n0.iroh.link` relays (1 each) | Direct: a relay at `87.99.151.110:443` over IPv4 and `2a01:4ff:f0:b1b3::1:443` over IPv6, plus 4 to 5 UDP sockets |
| `hub-browser`, fresh root, warm caches | passed, 56 s | iroh hosts only | No package traffic: `rv sync` and `uv sync` are served from the global caches, but `rv/library` and `.venv` are rebuilt into the new root |
| `hub-browser`, same root again | **flaky**: 1 of 3 passed | iroh hosts only | The three same-root reruns failed at `start-hub` (the hub did not answer `/health`), passed, and failed at `rebase` (the hub paused), in that order. See Open questions |
| `hub-browser`, proxy offline | passed, 51 s | all iroh hosts refused (`dns.iroh.link` 20 times) | The share still worked: the guest joined over direct sockets |
| `hub-vscode-clone`, cold VS Code | passed, 79 s | `main.vscode-cdn.net`, `www.vscode-unpkg.net`, iroh hosts | VS Code download not logged (above) |
| `hub-vscode-clone`, warm | passed, 51 s | same VS Code hosts (about 0.12 MB), iroh hosts | VS Code phones home on every launch |
| `hub-vscode-clone`, proxy offline | passed, 56 s | refused: VS Code CDN, `marketplace.visualstudio.com`, iroh hosts | |
| `vscode-share`, fresh root, warm caches | passed, 46 s | `main.vscode-cdn.net`, `www.vscode-unpkg.net` | No iroh traffic: this story has no `--share` |
| `vscode-share`, proxy offline | passed, 45 s | same hosts, all refused, plus `marketplace.visualstudio.com` | |
| Playground (free play), online | started, ran 40 s | iroh hosts only | The default preset (`hub-browser`) shares |
| Playground, proxy offline | started, ran 40 s | iroh hosts refused (`dns.iroh.link` 20 times) | |

The pkarr publish to `dns.iroh.link` retries with a growing delay for as long as it fails and logs a warning each time
(`Failed to publish to pkarr ... tunnel error`) in `hub.log`; it does not stop the story.

### Does run state persist across runs?

- **By default, no.** `Demo` creates `mkdtemp('/tmp/ge19-demo-')` for the root, and `rv/library` (36 MB), `.venv`
  (337 MB), the data directories, and the logs all live under it. Teardown does not delete it (`removeRoot` is for tests;
  "a person keeps theirs"), so each run leaves a `/tmp/ge19-demo-*` directory behind, and the next run builds the
  library and the venv again. With warm global caches (`~/.cache/uv`, `~/.cache/rv`) that costs no network, only time
  and disk; with cold caches it is the 109 MB R and Python download again.
- **With `--root <dir>`, the root is reused**, and so are `rv/library` and `.venv`, which `reset` also keeps within a
  run. Measurement and code agree on that. The measurement adds a caution: the story data (`data`, `data-hub`,
  `data-guest`, the journal's git state) is also reused, and reruns in one root were flaky.
- **Global caches matter.** The warm run's zero package traffic came from the caches outside the root. D8 moves them into
  the bundle (`cache/`), so a first run of the bundle downloads packages once per bundle directory.

## Needs follow-up

These are findings, not work done; D11 keeps them out of the epic.

1. **VS Code download ignores `HTTPS_PROXY`.** A colleague behind a corporate proxy gets a failed or hanging VS Code
   download that the other tools do not show. The bootstrap (plan 3.2) should say so, or fetch VS Code itself. File a
   strand if no plan covers it.
2. **Offline fallbacks.** Not needed for the stories to run (all passed with the proxy refusing everything and warm
   caches), but a cold machine with no network cannot start any story. An offline-ready bundle (packages vendored into
   the tarball) is a separate item.
3. **A relay-free `--share` mode.** Every `--share` story contacts n0's relays and `dns.iroh.link`, and keeps retrying the
   pkarr publish when they are unreachable. On one machine the connection is direct, so a mode that skips discovery and
   relays would remove the hosts from the README's list. Not measured: how long `q2 preview --share` waits when the
   relays are really unreachable (the code comments say up to about 10 seconds).
4. **Same-root reruns are flaky** (see Open questions). It matters because the bundle's `state/<preset>/` roots (D8) are
   reused on a second run.

## Open questions

- A true offline run (network off at the interface, so UDP and direct TCP fail too) needs the owner; this note's offline
  runs are proxy-level.
- The same-root failures (`start-hub` health, and a `rebase` that left the hub paused) were not diagnosed. They could be
  stale data from the previous run or load from other sessions on this machine, which was building concurrently. Three
  fresh-root runs passed and one of three same-root reruns did.
- Bytes for iroh relay and UDP traffic are not measured: `lsof` shows sockets, not volumes. The hosts and ports are the
  finding.
- The `q2` binary was a debug build; a release build changes nothing about the hosts contacted.
