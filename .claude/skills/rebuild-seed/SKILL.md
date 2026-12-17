---
name: rebuild-seed
description: Bring the designated seed checkout to the latest main and rebuild it from there, so working checkouts can start from its build with /copy-seed-build instead of building cold. Use when the user says "rebuild the seed", "refresh the seed build", "update the seed checkout", starts a new day and wants fresh builds everywhere, or invokes /rebuild-seed [path] [clean]. The seed's path comes from the argument or from Q2_SEED_CHECKOUT.
---

# rebuild-seed: refresh the seed checkout's build

A **seed** is a clone of this repo that nobody works in. It sits on `main`
and is rebuilt about once a day. Working checkouts then clone its `target/`
with `cargo xtask seed-target` (the `/copy-seed-build` skill) and recompile
only what differs from it. Background and measurements:
`crates/xtask/src/seed_target.rs` (module docs) and PR #1463.

This skill only touches the seed. It never changes the checkout the session
runs in.

## 1. Find the seed

In this order:

1. a path given as the argument;
2. `printenv Q2_SEED_CHECKOUT`.

If neither gives a path, stop and ask for one (and suggest exporting
`Q2_SEED_CHECKOUT` in the shell profile). Once you have the path, write it
out literally in every later command.

Then check, and stop with a plain explanation if any of these fails:

- The path is a git checkout of this repo (`git -C <seed> remote -v`).
- It is **not** the checkout this session runs in, and not one of its
  worktrees. A seed that someone works in defeats the point.
- `git -C <seed> status --porcelain` prints nothing. Do not stash, reset or
  clean someone's changes away; report them and stop.
- `git -C <seed> branch --show-current` is `main`. If it is not, ask before
  switching.

## 2. Update

```bash
git -C <seed> pull --ff-only origin main
```

If the pull is not a fast-forward, stop and report; the seed has local
commits and someone has to decide what to do with them.

## 3. Build

Run these from the seed (`cd <seed>` in the same command). They take several
minutes; run them in the background and wait.

```bash
cargo xtask build-all
cargo nextest run --workspace --no-run
```

- `build-all` builds the JS packages, the WASM module, the Rust workspace
  and the embedded docs.
- The `nextest --no-run` line compiles the test binaries, so a seeded
  checkout's first `cargo xtask test` does not build them cold. Skip it only
  if the user says they do not want test builds seeded.
- Add `cargo xtask build-all --release` only if the user asks for release
  builds. Everything under the seed's `target/` is cloned by
  `/copy-seed-build`, so a profile nobody uses is wasted time here and
  wasted clone time there.
- Do **not** run clippy in the seed. Clippy's units record the workspace
  `Cargo.toml` by absolute path and are dropped when a checkout is seeded.

### `clean`

With the argument `clean`, run `cargo clean` in the seed before building.
Do this when:

- a seeded checkout reports `build-script inputs differ from the seed's`
  for packages whose inputs did not change (leftovers of an older version
  of a build script in the seed's `target/`), or
- the seed's `target/` has grown large (`du -sh <seed>/target`; a clean
  build is about 14 GB), or
- it has not been cleaned for a week or so.

A clean rebuild costs a few more minutes and nothing else.

## 4. Report

- the seed's path and the commit it now sits at
  (`git -C <seed> log --oneline -1`);
- what was built (dev, tests, release) and how long it took;
- any step that failed, with its output. A seed whose build failed must not
  be used: say so explicitly.

Remind the user that working checkouts pick this up with `/copy-seed-build`,
and that nothing should be seeded from this checkout while it is building.

## Do not

- Do not push, commit, or create branches in the seed.
- Do not rebuild the seed while a `/copy-seed-build` from it is running.
- Do not seed the checkout this session runs in; that is `/copy-seed-build`.
