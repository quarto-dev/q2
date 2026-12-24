---
title: 'Gate 3 evidence'
description: 'The contract test results of the staging CI and of q2, with their commits.'
---

| Side | Commit | Result |
|---|---|---|
| Staging CI, `ci / contract` (run `51458702485`, logs in `gate2-logs.txt`) | `7815b4dcbab7b22e3b30bd2c63ca456390162304` | success |
| q2, `cargo xtask verify`, step 5 (`cargo nextest run --workspace`) | `d8fe14cf831f58a2a62825281af235a7d3f525dc` | 16 `pandoc_request_contract` and 25 `pandoc_host_profile` tests passed, 0 failed |

q2's subtree at `resources/pandoc-resources` has the tree id `dd245753c1297780400ac53f5d78f76d7eb18079`, which is the tree of the staging commit above.
