---
title: 'Nightly sweep: wait for a CI rerun before repairing again'
date: 2026-12-28
description: 'A red PR whose failures the bot has already looked at waits for a rerun or a push, instead of using up its repair attempts.'
status: done
braid:
  strand: bd-qlzrrbyz
---

## Overview

The sweep's repair pass runs after every fix. When a repair found only a flaky
failure, it asked a maintainer to rerun the job and pushed nothing. The PR was
still red, so the next pass repeated the request. On 2026-12-26, #1798 and #1800
each used all three attempts this way within an hour and were then parked.

`pr_status.py` now puts a red PR in `awaiting_rerun` when every failed check
finished before the bot's last repair comment. A rerun or a push gives the
checks later finish times, so the PR becomes eligible again by itself. Conflicts
with `main` are still repaired right away.

The rule compares times instead of reading a new marker, so it needs nothing
from the repair agent, and it also covers a repair that decided to change
nothing for another reason.

## Work items

- [x] Tests in `test_pr_status.py`, seen failing first
- [x] `awaiting_rerun` in `pr_status.py`
- [x] The new list in the workflow's schema and log
- [x] The skill: markers section and report sections
