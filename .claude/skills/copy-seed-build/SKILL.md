---
name: copy-seed-build
description: Replace this checkout's target/ with a copy-on-write clone of the seed checkout's build (cargo xtask seed-target), then build, so only what differs from the seed is recompiled. Use when the user says "copy the seed build", "seed this checkout", "seed this room", "start from the seed", wants a fast first build in a fresh clone or worktree, or invokes /copy-seed-build [path]. The seed's path comes from the argument or from Q2_SEED_CHECKOUT; the seed itself is refreshed with /rebuild-seed.
---

# copy-seed-build: start this checkout from the seed's build

`cargo xtask seed-target` clones the seed checkout's `target/` into this one
with copy-on-write clones and lines source mtimes up with the seed, so cargo
reuses every unit that is still valid here. A cold `cargo build --workspace`
is about 140s; seeded at the seed's commit it is under a second. Background:
`crates/xtask/src/seed_target.rs` (module docs) and PR #1463.

## 1. Find the seed

In this order:

1. a path given as the argument;
2. `printenv Q2_SEED_CHECKOUT`.

If neither gives a path, stop and ask. Write the path out literally in every
later command. Call the checkout this session runs in `<here>`
(`git rev-parse --show-toplevel`).

Stop with a plain explanation if:

- the seed has no `target/` (it was never built: run `/rebuild-seed`);
- the seed is `<here>`;
- the platform is Windows (`seed-target` needs APFS or a reflink
  filesystem).

## 2. Compare this checkout with the seed

```bash
git -C <seed> log --oneline -1
git -C <here> merge-base --is-ancestor <seed-commit> HEAD
```

- **Seed's commit is an ancestor of `HEAD`** (this checkout is at, or on a
  branch on top of, the seed's commit): the good case. Go on.
- **It is not**: seeding is still correct, because files that differ from
  the seed's are found by content and their crates rebuild. It just saves
  less the further apart the two are. Tell the user how far apart they are
  (`git rev-list --count --left-right <seed-commit>...HEAD`) and suggest
  merging or rebasing onto the seed's commit first, or running
  `/rebuild-seed` if the seed is the stale one. Do not merge, rebase or pull
  here on your own; if the user already said to go ahead regardless, go on.

Uncommitted changes in `<here>` are fine and are left alone.

## 3. Seed

`<here>` usually has a `target/` already, and `--replace` deletes it. That is
the point of the skill, so do not ask again, but do say in the report that
the previous `target/` is gone.

Run the command **from the seed**, with `--to`:

```bash
cd <seed> && cargo xtask seed-target --from <seed> --to <here> --replace
```

Running it from the seed uses the seed's already-built `xtask`, so nothing
is compiled into (or deleted out from under) `<here>`.

Read its output:

- `N source file(s) match the seed; M differ` — `M` is what this checkout
  changed relative to the seed.
- `dropped N cloned unit(s) that were tied to the seed's location` — a few
  hundred is normal when the seed has test builds.
- `build-script inputs differ from the seed's for: …` — those packages
  rebuild. Expected for packages that embed generated `dist/` trees this
  checkout has not built yet. If it names packages whose inputs cannot have
  changed, the seed's `target/` has stale leftovers: suggest
  `/rebuild-seed clean`.
- An error about different filesystems means a copy-on-write clone is
  impossible between the two paths. `--allow-copy` falls back to a full
  copy (slow, about 14 GB); use it only if the user agrees.

## 4. Build

From `<here>`:

```bash
cargo xtask build-all
```

Seeding covers only the cargo `target/`. The JS packages and the WASM module
are built here as usual (about four minutes cold), and `node_modules/` is
not copied. If the user only needs the Rust side, `cargo build --workspace`
is enough and takes seconds.

## 5. Report

- the seed's commit and how this checkout relates to it;
- the counts from `seed-target` (files that differ, units dropped, packages
  whose build scripts rerun);
- how long seeding and the build took, and whether the build succeeded;
- that the previous `target/` was replaced.

## Do not

- Do not seed from a seed that is being rebuilt, or whose last build failed.
- Do not change the seed checkout in any way (that is `/rebuild-seed`).
- Do not pull, merge, rebase or stash in this checkout as part of seeding.
