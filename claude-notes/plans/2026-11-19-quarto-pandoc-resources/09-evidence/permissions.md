---
title: 'QPR permission rows: evidence'
description: 'The command, output and SHAs of each owner-run permission row of plan 09.'
status: draft
---

One section per permission row, filled in after the owner has run it (plan 09).

## Row 2

Pushed by the owner's session on 2026-12-22 during plan 7.1 (the harness and the four Quarto 1 params blobs), to the private staging repo. The staging `main` was `e3018a1` (plan 1b's tip), an ancestor of the pushed tip, so the push was a fast-forward.

```bash
cd ~/src/quarto-pandoc-resources
git push staging main:main
#    e3018a1..af41b1e  main -> main
git ls-remote staging refs/heads/main
# af41b1ede51918a81d154db8968d1fc2b8c8fa50  refs/heads/main
```

- SHA required: the local `main` tip, `af41b1ede51918a81d154db8968d1fc2b8c8fa50`.
- SHA observed on staging: `af41b1ede51918a81d154db8968d1fc2b8c8fa50`.
- Later row 2 pushes (plans 1b and 1c) append their own commands here.
