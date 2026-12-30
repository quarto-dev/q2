---
title: 'Typst: load the page-background brand logo from the project root'
date: 2026-12-30
description: 'The page-background logo path is built relative to the project root, so a page whose output is in a subfolder compiles.'
status: done
---

Strand: `bd-nivskqyo`. Issue: <https://github.com/quarto-dev/q2/issues/1834>.

## Overview

`resolve_typst_brand_param` (`crates/quarto-core/src/stage/stages/pandoc_write.rs`) makes brand logo paths relative to the directory of the `.typ` file. `build_logo_param` (`crates/quarto-core/src/pandoc_filters/typst_brand.rs`) then put a `/` in front of the same path for the page background, and Typst reads that `/` as the project root. A page in a subfolder, a website page, or a project with `output-dir` got `image("/../logo.svg")`, which Typst refuses.

Now `build_logo_param` gets brand data whose paths are relative to the project root, so the page background is `image("/logo.svg")`, as in Quarto 1. The `brand` param, and so the `brand-logo` values that templates read, stays relative to the `.typ` file.

## Work items

- [x] Failing tests in `crates/quarto-core/tests/integration/typst_brand_logo.rs`: a subfolder page, `output-dir`, and a website with the brand in its own folder
- [x] Build the brand data for the page-background logo against the project root
- [x] Correct the doc comments
- [x] Render the issue's example with `q2 render`
