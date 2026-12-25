---
title: 'Quarto Pandoc Resources: plans'
date: 2026-12-03
description: 'The individual plans of the quarto-pandoc-resources epic, by block, with their dependencies.'
status: draft
---

The plans of the [quarto-pandoc-resources epic](../2026-11-19-quarto-pandoc-resources.md). The epic holds the decisions and the architecture; each plan below holds its own checklist, scope, details and acceptance. Every dependency is a whole completed plan.

Most plans change the shared `quarto-pandoc-resources` repo, and decision 128 makes each of them land on the repo's `main` and then rebase the `q2-carry` branch, so those plans serialize on the repo's `main` whatever their `files:` say. Ten of the plans that can run beside another carry `files:` front matter; derive the hot-file chains with `/epic-lanes chains`. Plans 08a and 08b also edit the same Lua hunks (`floatreftarget.lua`, `crossref/format.lua`) with no declared edge between them, so `/epic-lanes chains` must order them. Plans 02a, 03b, 04a, 04b, 06a, 08a, 08b and 08c all edit q2 under `crates/quarto-core/` or the recording fixtures.

## Block 0: Baseline

| Plan | Title | Depends on |
|---|---|---|
| [0](00-absorb-q1-head.md) | Absorb Quarto 1's head into q2 (baseline refresh) | nothing. |

## Block 1: The shared repo

| Plan | Title | Depends on |
|---|---|---|
| [1a](01a-repo-seed.md) | Seed the quarto-pandoc-resources repo | [0](00-absorb-q1-head.md). |
| [1b](01b-repo-machinery.md) | Repo CI, split publishing and Q1 import | [1a](01a-repo-seed.md). |
| [1c](01c-identity-job.md) | Q1 default-list identity job and the params guard | [1b](01b-repo-machinery.md), [7.1](07.1-null-seam-rehearsal.md). |

## Block 2: q2 consumes the repo

| Plan | Title | Depends on |
|---|---|---|
| [2a](02a-q2-consumes-repo.md) | q2 consumes the shared repo | [0](00-absorb-q1-head.md), [1a](01a-repo-seed.md), [2b](02b-staleness-alarm.md), [4a](04a-replay-mode.md). |
| [2b](02b-staleness-alarm.md) | Staleness alarm and the scheduled pull check | [0](00-absorb-q1-head.md). |

## Block 3: The registry and profile seam

| Plan | Title | Depends on |
|---|---|---|
| [3a](03a-seam-shared-repo.md) | Registry and profile seam, shared repo side | [5](05-bundle-splitting.md), [1c](01c-identity-job.md). |
| [3b](03b-seam-q2-side.md) | Registry and profile seam, q2 side | [3a](03a-seam-shared-repo.md), [2a](02a-q2-consumes-repo.md), [4b](04b-corpus.md). |

## Block 4: Replay and the corpus

| Plan | Title | Depends on |
|---|---|---|
| [4a](04a-replay-mode.md) | Replay mode, trace payload and first captures | [0](00-absorb-q1-head.md). |
| [4b](04b-corpus.md) | Corpus, fixtures, mutation check and the recording-set manifest | [4a](04a-replay-mode.md), [2a](02a-q2-consumes-repo.md). |

## Block 5: Declarative bundles

| Plan | Title | Depends on |
|---|---|---|
| [5](05-bundle-splitting.md) | Declarative bundles: members as registry entries | [1b](01b-repo-machinery.md), [2a](02a-q2-consumes-repo.md), [4a](04a-replay-mode.md), [7.1](07.1-null-seam-rehearsal.md). |

## Block 6: Pruning (future experiments, decision 171)

| Plan | Title | Depends on |
|---|---|---|
| [6a](06a-census.md) | Census and interference screen | [4a](04a-replay-mode.md), [5](05-bundle-splitting.md), [3b](03b-seam-q2-side.md), [4b](04b-corpus.md), [10](10-final-assembly.md). |
| [6b](06b-leave-one-out.md) | Leave-one-out loop and review queue (stub) | [6a](06a-census.md), [4b](04b-corpus.md). |

## Block 7: Quarto 1 adoption rehearsal

| Plan | Title | Depends on |
|---|---|---|
| [7.1](07.1-null-seam-rehearsal.md) | Null-seam rehearsal and the Q1 params blobs | [1a](01a-repo-seed.md). |
| [7.2](07.2-q1-proof-of-concept.md) | Quarto 1 takes the shared repo as subtrees (proof of concept with the seams) | [8b](08b-seam-consumers.md), [8c](08c-q2-rust-rows.md), [1c](01c-identity-job.md), [8a](08a-upstream-fixes.md). |
| [7.3](07.3-q1-revert-rehearsal.md) | Rehearse the Quarto 1 revert and state the rollback runbook | [1b](01b-repo-machinery.md), [7.1](07.1-null-seam-rehearsal.md). |

## Block 8: The patch rows

| Plan | Title | Depends on |
|---|---|---|
| [8a](08a-upstream-fixes.md) | Patch catalog and the upstream-fix rows (4, 8, 10, 11); it also carries the q2-originated rows 15 to 20 (decision 164), each with its own Q1-safety analysis, and row 21, the KOMA guard already in Q1 head | [1c](01c-identity-job.md), [3b](03b-seam-q2-side.md), [4a](04a-replay-mode.md), [4b](04b-corpus.md). |
| [8b](08b-seam-consumers.md) | Seam-consumer rows (1 to 3, 5, 6, 7, 9) | [3b](03b-seam-q2-side.md). |
| [8c](08c-q2-rust-rows.md) | q2 Rust rows (12 and 14) and the end of the patch work | [3b](03b-seam-q2-side.md), [8b](08b-seam-consumers.md). |

## Block 9: Gates and first push

| Plan | Title | Depends on |
|---|---|---|
| [9](09-gates-and-first-push.md) | Gates and first push | [0](00-absorb-q1-head.md), [1a](01a-repo-seed.md), [1b](01b-repo-machinery.md), [1c](01c-identity-job.md), [2a](02a-q2-consumes-repo.md), [2b](02b-staleness-alarm.md), [3a](03a-seam-shared-repo.md), [3b](03b-seam-q2-side.md), [4a](04a-replay-mode.md), [4b](04b-corpus.md), [5](05-bundle-splitting.md), [7.1](07.1-null-seam-rehearsal.md), [7.2](07.2-q1-proof-of-concept.md), [7.3](07.3-q1-revert-rehearsal.md), [8a](08a-upstream-fixes.md), [8b](08b-seam-consumers.md), [8c](08c-q2-rust-rows.md). |

## Block 10: Final assembly

| Plan | Title | Depends on |
|---|---|---|
| [10](10-final-assembly.md) | Final assembly and landing | [9](09-gates-and-first-push.md). |
