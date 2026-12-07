//! `cargo xtask build-ge-demo-image` — build the git-epochs demo Docker image (linux/arm64).
//!
//! Stages the same pruned tree as `build-ge-demo-bundle` (through the shared staging in
//! `build_ge_demo_bundle`, for the `linux-arm64` target), adds the Linux `q2` from
//! `demo/image/build-q2.sh`, writes `MANIFEST.json` and runs `docker build` on the staged root.
//! Plan 5.3 of `claude-notes/plans/2026-12-06-ge-demo-bundle-epic/`.

use anyhow::{Context, Result, bail};
use flate2::{Compression, write::GzEncoder};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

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
    /// After the build, write `docker save | gzip`, its `.sha256` and `IMAGE-NOTES.md` into the out directory.
    pub save: bool,
    /// The registry path for the printed push commands (default `ghcr.io/quarto-dev/git-epochs-demo`).
    pub registry: Option<String>,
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

/// GitHub's limit per release asset is 2 GiB; fail early below it so the surprise comes before the upload.
pub const ASSET_LIMIT_BYTES: u64 = 1900 * 1024 * 1024;

const DEFAULT_REGISTRY: &str = "ghcr.io/quarto-dev/git-epochs-demo";

const IMAGE_NOTES_TEXT: &str =
    include_str!("../../../vscode-sync-experiment/demo/image/IMAGE-NOTES.template.md");

/// `ge-demo-<short commit>-linux-arm64.image.tar.gz`.
pub fn image_tarball_name(manifest: &Value) -> String {
    let commit = manifest["commit"].as_str().unwrap_or("unknown");
    format!(
        "{}.image.tar.gz",
        crate::build_ge_demo_bundle::bundle_name_for(commit, Target::Linux)
    )
}

/// The `.sha256` content for a file on disk, hashed in chunks (the tarball is too big to read into memory).
/// Same two-space form as `build_ge_demo_bundle::sha256_line`.
pub fn sha256_file_line(path: &Path, file_name: &str) -> Result<String> {
    let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let hex: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(format!("{hex}  {file_name}\n"))
}

/// Fail, naming the options, when the compressed tarball exceeds the release-asset limit.
pub fn check_tarball_size(bytes: u64) -> Result<()> {
    if bytes <= ASSET_LIMIT_BYTES {
        return Ok(());
    }
    bail!(
        "the compressed image is {:.2} GiB, above the 1.9 GiB limit for a release asset (GitHub allows 2 GiB); \
         shrink the image, or publish it through the registry route instead",
        bytes as f64 / (1024.0 * 1024.0 * 1024.0)
    )
}

/// `ghcr.io/quarto-dev/git-epochs-demo:<short commit>` (with `-dirty` as `image_tag` adds it);
/// `registry` replaces the path for a fork.
pub fn registry_ref(manifest: &Value, registry: Option<&str>) -> String {
    let tag = image_tag(manifest);
    let version = tag.split_once(':').map_or("unknown", |(_, v)| v);
    format!("{}:{version}", registry.unwrap_or(DEFAULT_REGISTRY))
}

/// The commands the owner runs to publish to the registry. The xtask only prints them.
pub fn registry_commands(local_tag: &str, reference: &str) -> String {
    format!(
        "# Sign in once with a token that has the write:packages scope (and SSO authorization if the org requires it)\n\
         docker login ghcr.io\n\
         docker tag {local_tag} {reference}\n\
         docker push {reference}\n"
    )
}

/// The commands the owner runs to attach the tarball to the release that carries the macOS bundle.
pub fn publish_commands(tarball_name: &str, image_out: &Path, bundle_out: &Path) -> String {
    let tarball = image_out.join(tarball_name).display().to_string();
    let sha = image_out
        .join(format!("{tarball_name}.sha256"))
        .display()
        .to_string();
    let release = bundle_out.join("RELEASE-NOTES.md").display().to_string();
    let notes = image_out.join("IMAGE-NOTES.md").display().to_string();
    let combined = image_out.join("COMBINED-NOTES.md").display().to_string();
    format!(
        "shasum -a 256 -c {sha}\n\
         gh release upload <tag> {tarball} {sha} --repo quarto-dev/q2\n\
         cat {release} {notes} > {combined}\n\
         gh release edit <tag> --notes-file {combined}\n"
    )
}

/// Fill the image-notes template from the manifest. The tag is the literal text `<tag>`.
pub fn image_notes(manifest: &Value, registry: Option<&str>) -> String {
    let get = |k: &str| match &manifest[k] {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let dirty_note = if manifest["dirty"] == Value::Bool(true) {
        "The working tree had uncommitted changes when this image was built."
    } else {
        ""
    };
    let tarball = image_tarball_name(manifest);
    IMAGE_NOTES_TEXT
        .replace("{{commit}}", &get("commit"))
        .replace("{{built_at}}", &get("builtAt"))
        .replace("{{vscode_version}}", &get("vscodeVersion"))
        .replace("{{node_major}}", &get("nodeMajor"))
        .replace("{{dirty_note}}", dirty_note)
        .replace("{{tarball}}", &tarball)
        .replace("{{image_tag}}", &image_tag(manifest))
        .replace("{{ref}}", &registry_ref(manifest, registry))
}

/// `docker save <tag>` piped through gzip into `dest`; returns the compressed size.
fn save_image(tag: &str, dest: &Path) -> Result<u64> {
    let mut child = nested_command("docker")
        .args(["save", tag])
        .stdout(Stdio::piped())
        .spawn()
        .context("failed to run docker save")?;
    let mut stdout = child.stdout.take().context("no stdout from docker save")?;
    let file =
        std::fs::File::create(dest).with_context(|| format!("creating {}", dest.display()))?;
    let mut gz = GzEncoder::new(std::io::BufWriter::new(file), Compression::default());
    std::io::copy(&mut stdout, &mut gz)?;
    gz.finish()?.flush()?;
    let status = child.wait()?;
    if !status.success() {
        bail!("docker save {tag} failed ({status})");
    }
    Ok(std::fs::metadata(dest)?.len())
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
    if let Some(c) = info["commit"].as_str()
        && c != staged.commit
    {
        m["q2Commit"] = Value::String(c.to_string());
        std::fs::write(
            staged.bundle_root.join("MANIFEST.json"),
            serde_json::to_string_pretty(&m)? + "\n",
        )?;
    }
    let tag = image_tag(&m);
    let args = docker_build_args(&tag, &staged.bundle_root);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    step(&format!("docker {}", args.join(" ")), || {
        run_cmd(&root, "docker", &arg_refs)
    })?;
    println!("✓ {tag}");

    let registry = opts.registry.as_deref();
    if opts.save {
        let name = image_tarball_name(&m);
        let tarball = out_dir.join(&name);
        step(
            &format!("docker save {tag} | gzip > {}", tarball.display()),
            || {
                let size = save_image(&tag, &tarball)?;
                println!(
                    "  compressed size: {:.2} GiB",
                    size as f64 / (1024.0 * 1024.0 * 1024.0)
                );
                check_tarball_size(size)
            },
        )?;
        std::fs::write(
            out_dir.join(format!("{name}.sha256")),
            sha256_file_line(&tarball, &name)?,
        )?;
        std::fs::write(out_dir.join("IMAGE-NOTES.md"), image_notes(&m, registry))?;
        println!("\nTo publish the tarball (run by the owner; nothing here runs them):");
        let bundle_out = root.join("target/ge-demo-bundle");
        print!("{}", publish_commands(&name, &out_dir, &bundle_out));
    }
    println!("\nTo publish to the registry (run by the owner):");
    print!("{}", registry_commands(&tag, &registry_ref(&m, registry)));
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

    // ---- plan 5.5: tarball, checksum, notes, registry route ----

    #[test]
    fn the_tarball_name_carries_the_commit_and_platform() {
        let m = bundle::manifest_for(&input(false), bundle::Target::Linux);
        assert_eq!(
            image_tarball_name(&m),
            "ge-demo-012345678-linux-arm64.image.tar.gz"
        );
    }

    #[test]
    fn the_streaming_hash_matches_the_in_memory_sha256_line() {
        let dir = std::env::temp_dir().join(format!("ge-img-hash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.bin");
        let bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        let streamed = sha256_file_line(&file, "t.bin").unwrap();
        assert_eq!(streamed, bundle::sha256_line(&bytes, "t.bin"));
        // The two-space form `shasum -a 256 -c` accepts.
        assert!(streamed.contains("  t.bin\n"), "{streamed}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_size_check_names_the_options_above_the_limit_and_passes_below() {
        assert!(check_tarball_size(ASSET_LIMIT_BYTES).is_ok());
        let e = check_tarball_size(ASSET_LIMIT_BYTES + 1)
            .unwrap_err()
            .to_string();
        assert!(e.contains("1.9 GiB"), "{e}");
        assert!(e.contains("shrink") && e.contains("registry"), "{e}");
    }

    #[test]
    fn the_registry_ref_is_the_short_commit_under_the_default_path() {
        let m = bundle::manifest_for(&input(false), bundle::Target::Linux);
        assert_eq!(
            registry_ref(&m, None),
            "ghcr.io/quarto-dev/git-epochs-demo:012345678"
        );
        let d = bundle::manifest_for(&input(true), bundle::Target::Linux);
        assert_eq!(
            registry_ref(&d, None),
            "ghcr.io/quarto-dev/git-epochs-demo:012345678-dirty"
        );
        assert_eq!(
            registry_ref(&m, Some("ghcr.io/someone/git-epochs-demo")),
            "ghcr.io/someone/git-epochs-demo:012345678"
        );
    }

    #[test]
    fn the_registry_commands_tag_log_in_and_push_and_nothing_runs_them() {
        let text = registry_commands(
            "ge-demo:012345678",
            "ghcr.io/quarto-dev/git-epochs-demo:012345678",
        );
        assert!(text.contains("docker login ghcr.io"), "{text}");
        assert!(text.contains("write:packages"), "{text}");
        assert!(
            text.contains(
                "docker tag ge-demo:012345678 ghcr.io/quarto-dev/git-epochs-demo:012345678\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("docker push ghcr.io/quarto-dev/git-epochs-demo:012345678"),
            "{text}"
        );
        // The module prints these commands; it never runs `docker push` itself.
        let source = include_str!("build_ge_demo_image.rs");
        let runs_push = source
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .any(|l| l.contains("\"push\"") && !l.contains("assert"));
        assert!(!runs_push, "the xtask must not run docker push");
    }

    #[test]
    fn the_image_notes_are_filled_and_state_the_essentials() {
        let m = bundle::manifest_for(&input(false), bundle::Target::Linux);
        let notes = image_notes(&m, None);
        assert!(!notes.contains("{{"), "unfilled placeholder: {notes}");
        assert!(notes.contains(COMMIT), "{notes}");
        assert!(notes.contains("arm64 hosts only"), "{notes}");
        assert!(
            notes.contains("shasum -a 256 -c ge-demo-012345678-linux-arm64.image.tar.gz.sha256"),
            "{notes}"
        );
        assert!(
            notes.contains("docker load < ge-demo-012345678-linux-arm64.image.tar.gz"),
            "{notes}"
        );
        assert!(
            notes.contains("docker run --rm --init --shm-size=2g -p 127.0.0.1:6080:6080 ge-demo:012345678 stories"),
            "{notes}"
        );
        assert!(notes.contains("Control, not Command"), "{notes}");
        let r = "ghcr.io/quarto-dev/git-epochs-demo:012345678";
        assert!(notes.contains(&format!("docker pull {r}")), "{notes}");
        assert!(notes.contains(&format!("{r} stories")), "{notes}");
    }

    #[test]
    fn the_dirty_note_appears_only_for_a_dirty_tree() {
        let clean = image_notes(
            &bundle::manifest_for(&input(false), bundle::Target::Linux),
            None,
        );
        assert!(!clean.contains("uncommitted"), "{clean}");
        let dirty = image_notes(
            &bundle::manifest_for(&input(true), bundle::Target::Linux),
            None,
        );
        assert!(dirty.contains("uncommitted"), "{dirty}");
    }

    #[test]
    fn the_publish_commands_use_the_tag_placeholder_and_joined_paths() {
        let image_out = Path::new("/o/image");
        let bundle_out = Path::new("/o/bundle");
        let text = publish_commands("t.image.tar.gz", image_out, bundle_out);
        let tarball = image_out.join("t.image.tar.gz").display().to_string();
        let sha = image_out
            .join("t.image.tar.gz.sha256")
            .display()
            .to_string();
        assert!(
            text.contains(&format!(
                "gh release upload <tag> {tarball} {sha} --repo quarto-dev/q2"
            )),
            "{text}"
        );
        let combined = image_out.join("COMBINED-NOTES.md").display().to_string();
        let release = bundle_out.join("RELEASE-NOTES.md").display().to_string();
        let image_notes_path = image_out.join("IMAGE-NOTES.md").display().to_string();
        assert!(
            text.contains(&format!("cat {release} {image_notes_path} > {combined}")),
            "{text}"
        );
        assert!(
            text.contains(&format!("gh release edit <tag> --notes-file {combined}")),
            "{text}"
        );
    }
}
