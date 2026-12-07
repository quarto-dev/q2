//! `cargo xtask build-ge-demo-image` — build the git-epochs demo Docker image (linux/arm64).
//!
//! Stages the same pruned tree as `build-ge-demo-bundle` (through the shared staging in
//! `build_ge_demo_bundle`, for the `linux-arm64` target), adds the Linux `q2` from
//! `demo/image/build-q2.sh`, writes `MANIFEST.json` and runs `docker build` on the staged root.
//! Plan 5.3 of `claude-notes/plans/2026-12-06-ge-demo-bundle-epic/`.

use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::path::{Path, PathBuf};

use crate::build_ge_demo_bundle::{
    Target, build_extension, git, run_cmd, stage, step, write_manifest,
};
use crate::util::nested_command;

pub struct Options {
    /// Do not run `build-q2.sh`; fail with its command when `target/linux-arm64/q2` is missing or stale.
    pub skip_q2_build: bool,
    /// Use a `q2` built from another commit (records `q2Commit` in the manifest); for quick iteration.
    pub allow_stale_q2: bool,
    /// Where the staged tree goes (default `target/ge-demo-image`).
    pub out: Option<PathBuf>,
}

/// `ge-demo:<short commit>`, with `-dirty` when the staged tree had uncommitted changes.
pub fn image_tag(manifest: &Value) -> String {
    let commit = manifest["commit"].as_str().unwrap_or("unknown");
    let short: String = commit.chars().take(9).collect();
    let dirty = if manifest["dirty"].as_bool().unwrap_or(false) {
        "-dirty"
    } else {
        ""
    };
    format!("ge-demo:{short}{dirty}")
}

/// Where the Dockerfile sits inside a staged bundle root.
const DOCKERFILE: &str = "repo/vscode-sync-experiment/demo/image/Dockerfile";

/// The arguments of `docker build` for a staged bundle root. The Dockerfile comes from the staging.
pub fn docker_build_args(tag: &str, context: &Path) -> Vec<String> {
    vec![
        "build".into(),
        "--platform".into(),
        "linux/arm64".into(),
        "-t".into(),
        tag.into(),
        "-f".into(),
        context.join(DOCKERFILE).display().to_string(),
        context.display().to_string(),
    ]
}

const BUILD_Q2: &str = "vscode-sync-experiment/demo/image/build-q2.sh";

/// Whether `q2.build-info.json` says the binary was built from `commit`.
pub fn check_q2_build_info(info: &Value, commit: &str) -> Result<()> {
    match info["commit"].as_str() {
        Some(c) if c == commit => Ok(()),
        Some(c) => bail!(
            "target/linux-arm64/q2 was built from {} but the tree being staged is {}; rebuild it with {BUILD_Q2} \
             (or pass --allow-stale-q2 to use it anyway)",
            c.chars().take(9).collect::<String>(),
            commit.chars().take(9).collect::<String>()
        ),
        None => bail!(
            "target/linux-arm64/q2.build-info.json has no commit; rebuild the binary with {BUILD_Q2}"
        ),
    }
}

/// Whether `docker version --format '{{.Server.Os}}/{{.Server.Arch}}'` printed `linux/arm64`.
pub fn check_docker_server(version_output: &str) -> Result<()> {
    let got = version_output.trim();
    if got == "linux/arm64" {
        return Ok(());
    }
    if got.is_empty() {
        bail!(
            "no answer from the Docker server; start it (on a Mac: `colima start --cpu 6 --memory 12 --disk 80`)"
        );
    }
    bail!(
        "the Docker server is {got}, not linux/arm64; the image is arm64 only (D17). On a Mac, start colima with its default arm64 VM"
    );
}

pub fn run(opts: Options) -> Result<()> {
    let root = crate::verify::find_project_root()?;
    let docker_version = nested_command("docker")
        .args(["version", "--format", "{{.Server.Os}}/{{.Server.Arch}}"])
        .output()
        .context("failed to run docker; is it installed?")?;
    check_docker_server(&String::from_utf8_lossy(&docker_version.stdout))?;

    let q2 = root.join("target/linux-arm64/q2");
    let info_path = root.join("target/linux-arm64/q2.build-info.json");
    let commit = git(&root, &["rev-parse", "HEAD"])?.trim().to_string();
    let q2_state = || -> Result<()> {
        if !q2.is_file() {
            bail!("{} is missing", q2.display());
        }
        let info: Value = serde_json::from_str(
            &std::fs::read_to_string(&info_path)
                .with_context(|| format!("reading {}", info_path.display()))?,
        )?;
        if opts.allow_stale_q2 {
            return Ok(());
        }
        check_q2_build_info(&info, &commit)
    };
    if q2_state().is_err() {
        if opts.skip_q2_build {
            return q2_state().with_context(|| {
                format!("--skip-q2-build: the Linux q2 is not usable; build it with {BUILD_Q2}")
            });
        }
        step("build-q2.sh (the Linux q2)", || {
            run_cmd(&root, "bash", &[BUILD_Q2])
        })?;
        q2_state()?;
    }

    build_extension(&root)?;
    let out_dir = opts
        .out
        .unwrap_or_else(|| root.join("target/ge-demo-image"));
    let staged = stage(&root, &out_dir, Target::Linux, &q2)?;
    let mut m = write_manifest(&staged, true, Target::Linux)?;
    let info: Value = serde_json::from_str(&std::fs::read_to_string(&info_path)?)?;
    if let Some(c) = info["commit"].as_str() {
        if c != staged.commit {
            m["q2Commit"] = Value::String(c.to_string());
            std::fs::write(
                staged.bundle_root.join("MANIFEST.json"),
                serde_json::to_string_pretty(&m)? + "\n",
            )?;
        }
    }
    let tag = image_tag(&m);
    let args = docker_build_args(&tag, &staged.bundle_root);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    step(&format!("docker {}", args.join(" ")), || {
        run_cmd(&root, "docker", &arg_refs)
    })?;
    println!("✓ {tag}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_ge_demo_bundle as bundle;
    use serde_json::json;
    use std::path::{Path, PathBuf};

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn input(dirty: bool) -> bundle::ManifestInput {
        bundle::ManifestInput {
            commit: COMMIT.into(),
            dirty,
            built_at: "2026-12-07T10:00:00Z".into(),
            built: true,
            vscode_version: "1.101.2".into(),
            node_major: 24,
            files: vec![],
        }
    }

    #[test]
    fn image_tag_is_the_short_commit() {
        let m = bundle::manifest_for(&input(false), bundle::Target::Linux);
        assert_eq!(image_tag(&m), "ge-demo:012345678");
    }

    #[test]
    fn image_tag_marks_a_dirty_tree() {
        let m = bundle::manifest_for(&input(true), bundle::Target::Linux);
        assert_eq!(image_tag(&m), "ge-demo:012345678-dirty");
    }

    #[test]
    fn the_linux_manifest_names_its_platform_and_the_darwin_one_does_not() {
        let linux = bundle::manifest_for(&input(false), bundle::Target::Linux);
        assert_eq!(linux["platform"], "linux-arm64");
        assert_eq!(linux["commit"], COMMIT);
        let darwin = bundle::manifest_for(&input(false), bundle::Target::Darwin);
        assert!(darwin.get("platform").is_none(), "{darwin}");
        assert_eq!(darwin, bundle::manifest(&input(false)));
    }

    #[test]
    fn linux_staging_skips_the_darwin_only_native_module_check() {
        assert!(!bundle::Target::Linux.checks_node_pty_prebuild());
        assert!(bundle::Target::Darwin.checks_node_pty_prebuild());
    }

    #[test]
    fn the_image_files_are_staged_for_linux_and_never_for_darwin() {
        let tracked = vec![
            PathBuf::from("vscode-sync-experiment/demo/image/Dockerfile"),
            PathBuf::from("vscode-sync-experiment/demo/image/entrypoint.sh"),
            PathBuf::from("vscode-sync-experiment/demo/src/cli.ts"),
        ];
        let dirs = std::collections::BTreeSet::new();
        let dests = |t| -> Vec<String> {
            bundle::stage_plan_for(Path::new("/repo"), &tracked, &dirs, t)
                .iter()
                .map(|(_, d)| d.to_string_lossy().replace('\\', "/"))
                .collect()
        };
        let linux = dests(bundle::Target::Linux);
        assert!(
            linux
                .iter()
                .any(|d| d.ends_with("demo/image/entrypoint.sh")),
            "{linux:?}"
        );
        assert!(linux.iter().any(|d| d.ends_with("demo/image/Dockerfile")));
        let darwin = dests(bundle::Target::Darwin);
        assert!(
            !darwin.iter().any(|d| d.contains("demo/image/")),
            "{darwin:?}"
        );
        assert!(darwin.iter().any(|d| d.ends_with("demo/src/cli.ts")));
    }

    #[test]
    fn the_name_suffix_follows_the_target() {
        assert_eq!(
            bundle::bundle_name_for(COMMIT, bundle::Target::Linux),
            "ge-demo-012345678-linux-arm64"
        );
        assert_eq!(
            bundle::bundle_name_for(COMMIT, bundle::Target::Darwin),
            bundle::bundle_name(COMMIT)
        );
    }

    #[test]
    fn docker_build_command_line_is_exact() {
        let args = docker_build_args("ge-demo:012345678", Path::new("/o/stage"));
        let dockerfile = Path::new("/o/stage")
            .join("repo/vscode-sync-experiment/demo/image/Dockerfile")
            .display()
            .to_string();
        assert_eq!(
            args,
            [
                "build",
                "--platform",
                "linux/arm64",
                "-t",
                "ge-demo:012345678",
                "-f",
                dockerfile.as_str(),
                "/o/stage"
            ]
        );
    }

    #[test]
    fn q2_build_info_must_match_the_staged_commit() {
        let ok = json!({"commit": COMMIT, "dirty": false});
        assert!(check_q2_build_info(&ok, COMMIT).is_ok());
        let other = json!({"commit": "ffffffffffffffffffffffffffffffffffffffff"});
        let e = check_q2_build_info(&other, COMMIT).unwrap_err().to_string();
        assert!(e.contains("build-q2.sh"), "{e}");
        assert!(check_q2_build_info(&json!({}), COMMIT).is_err());
    }

    #[test]
    fn the_docker_server_must_be_linux_arm64() {
        assert!(check_docker_server("linux/arm64\n").is_ok());
        let e = check_docker_server("linux/amd64\n")
            .unwrap_err()
            .to_string();
        assert!(e.contains("linux/arm64"), "{e}");
        assert!(check_docker_server("").is_err());
    }
}
