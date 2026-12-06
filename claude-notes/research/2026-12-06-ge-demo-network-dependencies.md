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
