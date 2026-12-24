//! Copies the two committed JS bundles this crate embeds into `OUT_DIR`.
//!
//! They live under `ts-packages/`, outside this package, and cargo
//! records a file embedded from outside the package by absolute path,
//! which ties the crate's build fingerprint to the location of the
//! checkout (bd-brei3r4s). `src/engine/ts_process.rs` and
//! `src/extension/build.rs` embed the `OUT_DIR` copies instead.
//!
//! Also watches `filter-host/filters`, which `quarto-core` embeds itself, so
//! that a new file there re-embeds it.
//!
//! Files under `resources/` do not belong here: they are embedded by the
//! `quarto-resources` crate, whose package root is `resources/`.

use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    quarto_build_support::watch_dir(std::path::Path::new("filter-host/filters"));

    let ts_packages = manifest_dir.join("..").join("..").join("ts-packages");

    quarto_build_support::embed_file(
        &ts_packages
            .join("quarto-engine-host-node")
            .join("dist")
            .join("engine-host-node.mjs"),
        "engine-host-node.mjs",
    );
    quarto_build_support::embed_file(
        &ts_packages
            .join("quarto-ts-bundle")
            .join("dist")
            .join("ts-bundle.mjs"),
        "ts-bundle.mjs",
    );
}
