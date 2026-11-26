---
title: 'Git epochs: overview for contributors'
date: 2026-11-26
description: 'The mental model, the pipeline, and the owner, follower, and clone peer split behind git-aware sync, with links into the normative contract.'
---

This page orients you before you read the
[registry and index contract](git-epoch-registry-contract.md), which is normative.
The [epic](../plans/2026-11-18-git-epochs-epic.md) records why each decision went the way it did.

## The mental model

A synced file is an Automerge document. Git changes what a file contains in two
different ways, and the system must tell them apart:

- A **commit** does not rewrite the file. The document that already holds the text stays;
  only its label changes.
- A **checkout, pull, rebase, or reset** rewrites the file. The text on disk no longer
  continues the document's history, so syncing it as an edit would corrupt collaborators' work.

The **blob id** is git's content hash of a file at HEAD. It is a lookup key, not the
document's identity. A commit moves a document forward to the new blob, so one document can
live under several blobs over time. Two peers on the same blob, on any clone or branch, find
the same document and edit together. Two peers on different blobs are in different documents
and never merge.

The **registry** (the sidecar document) answers "which document stands for this path at this
blob?" Its entries are flat and keyed by path, blob id, and document id, so concurrent writers never
overwrite each other. The canonical document for a blob is the one with the lowest
`(generation, docId)` that is not retired.

## The pipeline

Every disk peer runs the same five steps, in Rust (`crates/quarto-git-epochs`) and in
TypeScript (`ts-packages/quarto-git-epochs`). Shared fixtures keep the two in agreement.

1. **Detect.** Watch for change: file events, and the git state that explains them.
2. **Gate.** Pause sync in both directions while git holds a lock or a state marker is
   present, so a half-written tree never merges.
3. **Classify.** Decide commit or rewrite: the file on disk equals what was last synced
   (commit), or it does not (rewrite). The reflog subject breaks ties.
4. **Arrive.** After a rewrite, look up the new blob in the registry and attach to the
   canonical document, or create one. The contract's arrival table has the cases.
5. **Flip.** The owner alone changes the project's pointer (`files[path]` in the index)
   to the new document. Followers read the pointer and swap.

## Owner, follower, and clone peer

| Role | Examples | Checkout of its own | Writes the pointer |
|---|---|---|---|
| Owner | A `q2 preview --git track` hub; the folder that originated a project | Yes | Yes |
| Follower | Browsers, the MCP server, extension mirror and editor-only folders | No | No |
| Clone peer | The extension attached to a user's clone | Yes | No |

Ownership is static. It is a convention each client follows, not a permission. The index
holds an `owner` key for an extension-originated project, and a hub-created project has none.

Followers swap through one shared module (`ts-packages/quarto-git-epochs`, the swap module) and
share one set of notice texts (`notices.ts`). The hub adopts the same registry and arrival
rules as the extension, with no private registry of its own.

## Where to read next

- Decision tables for sidecar, index version 4, arrival, startup, and classifier:
  [the contract](git-epoch-registry-contract.md).
- Guarantees users get and gaps they accept: `docs/guides/projects/sharing-git-projects.qmd`.
- The held items and what the epic learned: the epic's "Held items" section.
