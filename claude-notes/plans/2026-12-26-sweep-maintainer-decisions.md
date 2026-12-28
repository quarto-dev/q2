---
title: 'Nightly sweep: binding maintainer decisions'
date: 2026-12-26
description: 'A named maintainer can answer an open question in an issue comment, and the gate, fix and repair agents of the nightly sweep treat the answer as final.'
status: done
braid:
  strand: bd-l5zfmdeg
---

## Overview

The gate rejects issues that need a product decision and asks for a comment
that settles it. Until now the answer carried no special weight: the agents saw
it as one more member comment, it couldn't narrow the scope or allow a larger
fix, and repair agents never saw it, because they only read the PR.

## Design

- **Who:** `DECIDERS` in `.claude/workflows/nightly-autofix.js`, separate from
  the per-run `trust=` list. Letting someone's text in is not the same as
  letting them decide.
- **How agents recognize one:** `select_candidates.py --decider` puts these
  comments in a section above the issue body. Everything another person wrote
  comes after the body heading, so a comment can't forge a decision.
- **What doesn't count:** comments someone else edited, and comments with the
  AI label, since Claude also posts from maintainers' accounts.
- **Repairs:** the PR body quotes the decision, and repair mode reads it there.
- **Gate version:** not bumped. A new comment already makes an issue eligible
  again, and a bump would gate every rejected issue again.

## Work items

- [x] Tests in `test_select_candidates.py`, seen failing first
- [x] `--decider` in `select_candidates.py`
- [x] `DECIDERS` and prompts in the workflow
- [x] Rules in both skills
