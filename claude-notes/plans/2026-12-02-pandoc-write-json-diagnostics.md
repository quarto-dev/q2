---
title: "Surface JSON writer diagnostics in pandoc-write (GH #1322)"
date: 2026-12-02
description: "The pandoc-write stage keeps the pampa JSON writer's diagnostics instead of reducing them to a count."
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in PR #1454; follow-up bd-0k06pvxf
---

Strand: bd-wi0fzsku. Issue: <https://github.com/quarto-dev/q2/issues/1322>.

## Overview

**Current behaviour.** `PandocWriteStage::prepare` in
`crates/quarto-core/src/stage/stages/pandoc_write.rs` serializes the AST
with `pampa::writers::json::write_with_config`. When that returns
`Err(Vec<DiagnosticMessage>)`, the stage maps it to
`PipelineError::stage_error(name, "failed to serialize AST to Pandoc JSON (N diagnostics)")`,
so the writer's messages and their source locations are dropped. Every
pandoc-backed format (docx, json, native, plain, ...) is affected.

**New behaviour.** The writer's diagnostics travel through
`PipelineError::stage_error_with_diagnostics`, which the pandoc version
gate in the same file already uses, so the console output and
`--json-errors` show each message with its location.

The parse-time diagnostic for a stray `{key=value}` is a separate issue
(GH #1444) and out of scope here.

## Work items

- [x] Extract a small `write_pandoc_input_json` helper around the JSON
      writer call so the error mapping is unit-testable.
- [x] Unit test: an AST with an `Inline::Attr` yields a `StageError`
      carrying the Q-3-32 "Standalone attribute not supported in JSON
      format" diagnostic.
- [x] Pass the writer's diagnostics through
      `stage_error_with_diagnostics`.
- [x] Verify: quarto-core nextest, clippy (host + Windows cross), xtask
      lint, notes render.
