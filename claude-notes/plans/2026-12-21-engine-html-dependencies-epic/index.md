---
title: 'Engine HTML dependencies in non-static previews: plans'
date: 2026-12-21
description: 'The individual plans of the engine HTML dependencies epic, by block, with their dependencies.'
status: draft
---

The plans of the [engine HTML dependencies epic](../2026-12-17-engine-html-dependencies-nonstatic-preview.md). The epic holds the decisions and the architecture; each plan below holds its own checklist (tests first), scope, details and acceptance. Every dependency is a whole completed plan. Plans 2.1a and 2.1b both edit `crates/quarto-core/src/dependency.rs`; they are ordered by their dependency, so run 2.1a first. Plans 2.2 and 3.1 touch different files from each other. Plan 5.2 edits the epic document itself, after every other plan. No other plans share files.

## Block 0: Confirm

| Plan | Title | Depends on |
|---|---|---|
| [0.1](00.1-confirm-route-and-dependency-only-test.md) | Confirm the route and run the dependency-only test | nothing. |

## Block 1: Record field

| Plan | Title | Depends on |
|---|---|---|
| [1.1](01.1-record-field-for-dependency-bytes.md) | The record field for dependency bytes | nothing. |

## Block 2: Derivation

| Plan | Title | Depends on |
|---|---|---|
| [2.1a](02.1a-dependency-planner-exposure.md) | Expose the dependency planner for a record | nothing. |
| [2.1b](02.1b-head-text-derivation.md) | Derive inline head text from planned dependencies | [2.1a](02.1a-dependency-planner-exposure.md). |
| [2.2](02.2-splice-hook.md) | Hook the derivation into the record splice | [1.1](01.1-record-field-for-dependency-bytes.md), [2.1b](02.1b-head-text-derivation.md). |

## Block 3: Writer

| Plan | Title | Depends on |
|---|---|---|
| [3.1](03.1-writer-embeds-dependency-bytes.md) | The writer embeds dependency bytes | [1.1](01.1-record-field-for-dependency-bytes.md), [2.1a](02.1a-dependency-planner-exposure.md). |

## Block 4: Verify

| Plan | Title | Depends on |
|---|---|---|
| [4.1](04.1-verify-end-to-end.md) | Verify end to end | [0.1](00.1-confirm-route-and-dependency-only-test.md), [2.2](02.2-splice-hook.md), [3.1](03.1-writer-embeds-dependency-bytes.md). |

## Block 5: Documentation and closeout

| Plan | Title | Depends on |
|---|---|---|
| [5.1](05.1-documentation.md) | Document the limits for extension authors | [2.2](02.2-splice-hook.md), [3.1](03.1-writer-embeds-dependency-bytes.md). |
| [5.2](05.2-closeout.md) | Closeout and bookkeeping | all plans. |
