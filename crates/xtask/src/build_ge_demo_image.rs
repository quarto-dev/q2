//! `cargo xtask build-ge-demo-image` — build the git-epochs demo Docker image (linux/arm64 or linux/amd64).
//!
//! Stages the same pruned tree as `build-ge-demo-bundle` (through the shared staging in
//! `build_ge_demo_bundle`, for the `linux-arm64` or `linux-x64` target), adds the Linux `q2` from
//! `demo/image/build-q2.sh`, writes `MANIFEST.json` and runs `docker build` on the staged root.
//! Plan 5.3 of `claude-notes/plans/2026-12-06-ge-demo-bundle-epic/`; the architecture choice is plan 6.3.

use anyhow::{Context, Result, bail};
use flate2::{Compression, write::GzEncoder};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::build_ge_demo_bundle::{
    Arch, Target, build_extension, git, run_cmd, stage, step, write_manifest,
};
use crate::util::nested_command;

pub struct Options {
    /// The architecture to build: `--arch`, or the host's.
    pub arch: Arch,
    /// Do not run `build-q2.sh`; fail with its command when `target/linux-<arch>/q2` is missing or stale.
    pub skip_q2_build: bool,
    /// Use a `q2` built from another commit (records `q2Commit` in the manifest); for quick iteration.
    pub allow_stale_q2: bool,
    /// Where the staged tree goes (default `target/ge-demo-image`, or `target/ge-demo-image-x64`).
    pub out: Option<PathBuf>,
    /// After the build, write `docker save | gzip`, its `.sha256` and `IMAGE-NOTES.md` into the out directory.
    pub save: bool,
    /// The registry path for the printed push commands (default `ghcr.io/quarto-dev/git-epochs-demo`).
    pub registry: Option<String>,
}

/// The architecture a staged manifest describes: its `platform` key, and arm64 when the key is absent (every
/// manifest written before plan 6.3 was arm64).
pub fn arch_of(manifest: &Value) -> Arch {
    match manifest["platform"].as_str() {
        Some(p) if p == Arch::X64.suffix() => Arch::X64,
        _ => Arch::Arm64,
    }
}

/// `ge-demo:<short commit>`, with `-dirty` when the staged tree had uncommitted changes. The x64 image carries an
/// `-amd64` suffix, so both architectures can sit in one local image store; the arm64 tag is unchanged.
pub fn image_tag(manifest: &Value) -> String {
    let commit = manifest["commit"].as_str().unwrap_or("unknown");
    let short: String = commit.chars().take(9).collect();
    let dirty = if manifest["dirty"].as_bool().unwrap_or(false) {
        "-dirty"
    } else {
        ""
    };
    let arch = match arch_of(manifest) {
        Arch::Arm64 => "",
        Arch::X64 => "-amd64",
    };
    format!("ge-demo:{short}{dirty}{arch}")
}

/// Where the Dockerfile sits inside a staged bundle root.
const DOCKERFILE: &str = "repo/vscode-sync-experiment/demo/image/Dockerfile";

/// The arguments of `docker build` for a staged bundle root. The Dockerfile comes from the staging.
pub fn docker_build_args(arch: Arch, tag: &str, context: &Path) -> Vec<String> {
    vec![
        "build".into(),
        "--platform".into(),
        arch.docker_platform().into(),
        "-t".into(),
        tag.into(),
        "-f".into(),
        context.join(DOCKERFILE).display().to_string(),
        context.display().to_string(),
    ]
}

const BUILD_Q2: &str = "vscode-sync-experiment/demo/image/build-q2.sh";

/// The arguments of `bash` that build the Linux `q2` for `arch`.
pub fn build_q2_args(arch: Arch) -> Vec<String> {
    vec![BUILD_Q2.into(), "--arch".into(), arch.flag().into()]
}

/// The Linux `q2` and its build info, as `build-q2.sh --arch` writes them.
pub fn q2_paths(root: &Path, arch: Arch) -> (PathBuf, PathBuf) {
    let dir = root.join(arch.q2_dir());
    (dir.join("q2"), dir.join("q2.build-info.json"))
}

/// Where the staged tree and the saved tarball go by default. The arm64 directory keeps its old name; x64 has its
/// own, so building both never overwrites the other's notes.
pub fn default_out_dir(root: &Path, arch: Arch) -> PathBuf {
    match arch {
        Arch::Arm64 => root.join("target/ge-demo-image"),
        Arch::X64 => root.join("target/ge-demo-image-x64"),
    }
}

/// Whether `q2.build-info.json` says the binary was built from `commit`.
pub fn check_q2_build_info(info: &Value, commit: &str, arch: Arch) -> Result<()> {
    let dir = arch.q2_dir();
    let rebuild = format!("{BUILD_Q2} --arch {}", arch.flag());
    match info["commit"].as_str() {
        Some(c) if c == commit => Ok(()),
        Some(c) => bail!(
            "{dir}/q2 was built from {} but the tree being staged is {}; rebuild it with {rebuild} \
             (or pass --allow-stale-q2 to use it anyway)",
            c.chars().take(9).collect::<String>(),
            commit.chars().take(9).collect::<String>()
        ),
        None => {
            bail!("{dir}/q2.build-info.json has no commit; rebuild the binary with {rebuild}")
        }
    }
}

/// Whether `docker version --format '{{.Server.Os}}/{{.Server.Arch}}'` printed the platform of `arch`. The
/// server must be that architecture natively: emulating one on the other is too slow for Electron (D17).
pub fn check_docker_server(arch: Arch, version_output: &str) -> Result<()> {
    let got = version_output.trim();
    let want = arch.docker_server_answer();
    if got == want {
        return Ok(());
    }
    if got.is_empty() {
        bail!(
            "no answer from the Docker server; start it (on a Mac: `colima start --cpu 6 --memory 12 --disk 80`; \
             on Windows: start Docker Engine in WSL2)"
        );
    }
    bail!(
        "--arch {} needs a Docker server of {want}, but the server is {got}. The build must run natively, because \
         emulating one architecture on the other is too slow (D17); use a {want} machine or VM, or pass --arch for \
         the server you have",
        arch.flag()
    );
}

/// GitHub's limit per release asset is 2 GiB; fail early below it so the surprise comes before the upload.
pub const ASSET_LIMIT_BYTES: u64 = 1900 * 1024 * 1024;

const DEFAULT_REGISTRY: &str = "ghcr.io/quarto-dev/git-epochs-demo";

const IMAGE_NOTES_TEXT: &str =
    include_str!("../../../vscode-sync-experiment/demo/image/IMAGE-NOTES.template.md");

/// `ge-demo-<short commit>-linux-arm64.image.tar.gz`, or `...-linux-x64.image.tar.gz`.
pub fn image_tarball_name(manifest: &Value) -> String {
    let commit = manifest["commit"].as_str().unwrap_or("unknown");
    format!(
        "{}.image.tar.gz",
        crate::build_ge_demo_bundle::bundle_name_for(commit, Target::Linux(arch_of(manifest)))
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

/// The joined manifest's reference, `ghcr.io/quarto-dev/git-epochs-demo:<short commit>` (with `-dirty` as
/// `image_tag` adds it): one `docker pull` of it serves both architectures. `registry` replaces the path for a fork.
pub fn registry_joined_ref(manifest: &Value, registry: Option<&str>) -> String {
    let commit = manifest["commit"].as_str().unwrap_or("unknown");
    let short: String = commit.chars().take(9).collect();
    let dirty = if manifest["dirty"].as_bool().unwrap_or(false) {
        "-dirty"
    } else {
        ""
    };
    format!("{}:{short}{dirty}", registry.unwrap_or(DEFAULT_REGISTRY))
}

/// This architecture's tag, `<joined>-arm64` or `<joined>-amd64`. Both are suffixed (decided by the owner, plan 6.3):
/// the unsuffixed tag belongs to the joined manifest alone.
pub fn registry_ref(manifest: &Value, registry: Option<&str>) -> String {
    format!(
        "{}-{}",
        registry_joined_ref(manifest, registry),
        arch_of(manifest).registry_suffix()
    )
}

/// The commands the owner runs to publish to the registry: push this architecture's tag, then (once both are
/// pushed) join them under the unsuffixed tag. The xtask only prints them.
pub fn registry_commands(local_tag: &str, reference: &str, joined: &str) -> String {
    let arm = format!("{joined}-{}", Arch::Arm64.registry_suffix());
    let amd = format!("{joined}-{}", Arch::X64.registry_suffix());
    format!(
        "# Sign in once with a token that has the write:packages scope (and SSO authorization if the org requires it)\n\
         docker login ghcr.io\n\
         docker tag {local_tag} {reference}\n\
         docker push {reference}\n\
         # After both architectures are pushed, join them under one tag, so one `docker pull` serves either host:\n\
         docker buildx imagetools create -t {joined} {arm} {amd}\n"
    )
}

/// The commands the owner runs to attach the tarball to the release that carries the macOS bundle. The arm64
/// image's notes start from the bundle's release notes; another architecture's are appended to the release's
/// current notes, so the first architecture's section is not lost.
pub fn publish_commands(
    arch: Arch,
    tarball_name: &str,
    image_out: &Path,
    bundle_out: &Path,
) -> String {
    let tarball = image_out.join(tarball_name).display().to_string();
    let sha = image_out
        .join(format!("{tarball_name}.sha256"))
        .display()
        .to_string();
    let notes = image_out.join("IMAGE-NOTES.md").display().to_string();
    let combined = image_out.join("COMBINED-NOTES.md").display().to_string();
    let upload = format!(
        "shasum -a 256 -c {sha}\n\
         gh release upload <tag> {tarball} {sha} --repo quarto-dev/q2\n"
    );
    let notes_commands = match arch {
        Arch::Arm64 => {
            let release = bundle_out.join("RELEASE-NOTES.md").display().to_string();
            format!("cat {release} {notes} > {combined}\n")
        }
        Arch::X64 => {
            let current = image_out.join("RELEASE-BODY.md").display().to_string();
            format!(
                "gh release view <tag> --repo quarto-dev/q2 --json body --jq .body > {current}\n\
                 cat {current} {notes} > {combined}\n"
            )
        }
    };
    format!("{upload}{notes_commands}gh release edit <tag> --notes-file {combined}\n")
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
    let (arch_label, arch_hosts, other_label) = match arch_of(manifest) {
        Arch::Arm64 => ("arm64", "Apple Silicon Macs and arm64 Linux", "x86_64"),
        Arch::X64 => (
            "x86_64",
            "Intel and AMD machines, Windows through WSL2, and x86_64 Linux",
            "arm64",
        ),
    };
    IMAGE_NOTES_TEXT
        .replace("{{arch_label}}", arch_label)
        .replace("{{arch_hosts}}", arch_hosts)
        .replace("{{other_label}}", other_label)
        .replace("{{commit}}", &get("commit"))
        .replace("{{built_at}}", &get("builtAt"))
        .replace("{{vscode_version}}", &get("vscodeVersion"))
        .replace("{{node_major}}", &get("nodeMajor"))
        .replace("{{dirty_note}}", dirty_note)
        .replace("{{tarball}}", &tarball)
        .replace("{{image_tag}}", &image_tag(manifest))
        .replace("{{ref}}", &registry_joined_ref(manifest, registry))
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
    let arch = opts.arch;
    check_docker_server(arch, &String::from_utf8_lossy(&docker_version.stdout))?;

    let (q2, info_path) = q2_paths(&root, arch);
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
        check_q2_build_info(&info, &commit, arch)
    };
    if q2_state().is_err() {
        let build_q2 = build_q2_args(arch);
        if opts.skip_q2_build {
            return q2_state().with_context(|| {
                format!(
                    "--skip-q2-build: the Linux q2 is not usable; build it with {}",
                    build_q2.join(" ")
                )
            });
        }
        let build_q2_refs: Vec<&str> = build_q2.iter().map(String::as_str).collect();
        step("build-q2.sh (the Linux q2)", || {
            run_cmd(&root, "bash", &build_q2_refs)
        })?;
        q2_state()?;
    }

    build_extension(&root)?;
    let out_dir = opts.out.unwrap_or_else(|| default_out_dir(&root, arch));
    let staged = stage(&root, &out_dir, Target::Linux(arch), &q2)?;
    let mut m = write_manifest(&staged, true, Target::Linux(arch))?;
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
    let args = docker_build_args(arch, &tag, &staged.bundle_root);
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
        print!("{}", publish_commands(arch, &name, &out_dir, &bundle_out));
    }
    println!("\nTo publish to the registry (run by the owner):");
    print!(
        "{}",
        registry_commands(
            &tag,
            &registry_ref(&m, registry),
            &registry_joined_ref(&m, registry)
        )
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_ge_demo_bundle as bundle;
    use serde_json::json;
    use std::path::{Path, PathBuf};

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    /// The image's Dockerfile, read at compile time for the portability lint (plan 6.3).
    const DOCKERFILE_TEXT: &str =
        include_str!("../../../vscode-sync-experiment/demo/image/Dockerfile");

    /// The `RUN` instructions of a Dockerfile, each joined across its backslash continuations with runs of
    /// whitespace collapsed to one space. Comment lines are skipped.
    fn dockerfile_run_instructions(text: &str) -> Vec<String> {
        let mut runs = Vec::new();
        let mut current: Option<String> = None;
        for line in text.lines() {
            if line.trim_start().starts_with('#') {
                continue;
            }
            let mut cur = match current.take() {
                Some(mut continued) => {
                    continued.push(' ');
                    continued.push_str(line);
                    continued
                }
                None => match line.trim_start().strip_prefix("RUN ") {
                    Some(rest) => rest.to_string(),
                    None => continue,
                },
            };
            let kept = cur.trim_end().len();
            if cur[..kept].ends_with('\\') {
                cur.truncate(kept - 1);
                current = Some(cur);
            } else {
                runs.push(cur.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }
        runs
    }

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
        let m = bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::Arm64));
        assert_eq!(image_tag(&m), "ge-demo:012345678");
    }

    #[test]
    fn image_tag_marks_a_dirty_tree() {
        let m = bundle::manifest_for(&input(true), bundle::Target::Linux(Arch::Arm64));
        assert_eq!(image_tag(&m), "ge-demo:012345678-dirty");
    }

    #[test]
    fn the_linux_manifest_names_its_platform_and_the_darwin_one_does_not() {
        let linux = bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::Arm64));
        assert_eq!(linux["platform"], "linux-arm64");
        assert_eq!(linux["commit"], COMMIT);
        let darwin = bundle::manifest_for(&input(false), bundle::Target::Darwin);
        assert!(darwin.get("platform").is_none(), "{darwin}");
        assert_eq!(darwin, bundle::manifest(&input(false)));
    }

    #[test]
    fn linux_staging_skips_the_darwin_only_native_module_check() {
        assert!(!bundle::Target::Linux(Arch::Arm64).checks_node_pty_prebuild());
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
        let linux = dests(bundle::Target::Linux(Arch::Arm64));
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
            bundle::bundle_name_for(COMMIT, bundle::Target::Linux(Arch::Arm64)),
            "ge-demo-012345678-linux-arm64"
        );
        assert_eq!(
            bundle::bundle_name_for(COMMIT, bundle::Target::Darwin),
            bundle::bundle_name(COMMIT)
        );
    }

    #[test]
    fn docker_build_command_line_is_exact() {
        let args = docker_build_args(Arch::Arm64, "ge-demo:012345678", Path::new("/o/stage"));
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
        assert!(check_q2_build_info(&ok, COMMIT, Arch::Arm64).is_ok());
        let other = json!({"commit": "ffffffffffffffffffffffffffffffffffffffff"});
        let e = check_q2_build_info(&other, COMMIT, Arch::Arm64)
            .unwrap_err()
            .to_string();
        assert!(e.contains("build-q2.sh"), "{e}");
        assert!(check_q2_build_info(&json!({}), COMMIT, Arch::Arm64).is_err());
    }

    #[test]
    fn the_docker_server_must_be_linux_arm64() {
        assert!(check_docker_server(Arch::Arm64, "linux/arm64\n").is_ok());
        let e = check_docker_server(Arch::Arm64, "linux/amd64\n")
            .unwrap_err()
            .to_string();
        assert!(e.contains("linux/arm64"), "{e}");
        assert!(check_docker_server(Arch::Arm64, "").is_err());
    }

    // ---- plan 6.3: x86_64 ----

    #[test]
    fn the_docker_server_check_accepts_only_the_requested_arch_and_names_both() {
        assert!(check_docker_server(Arch::X64, "linux/amd64\n").is_ok());
        let e = check_docker_server(Arch::X64, "linux/arm64\n")
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("linux/amd64") && e.contains("linux/arm64"),
            "{e}"
        );
        let e = check_docker_server(Arch::Arm64, "linux/amd64\n")
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("linux/amd64") && e.contains("linux/arm64"),
            "{e}"
        );
        assert!(e.contains("--arch"), "the error names the flag: {e}");
        assert!(check_docker_server(Arch::X64, "").is_err());
        assert!(check_docker_server(Arch::X64, "windows/amd64").is_err());
    }

    #[test]
    fn the_x64_build_command_names_linux_amd64() {
        let args = docker_build_args(Arch::X64, "ge-demo:012345678-amd64", Path::new("/o/stage"));
        assert_eq!(&args[..3], ["build", "--platform", "linux/amd64"]);
        assert_eq!(args[4], "ge-demo:012345678-amd64");
    }

    #[test]
    fn the_x64_names_follow_the_arch_and_the_arm64_names_do_not_move() {
        let x = bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::X64));
        assert_eq!(x["platform"], "linux-x64");
        assert_eq!(arch_of(&x), Arch::X64);
        assert_eq!(image_tag(&x), "ge-demo:012345678-amd64");
        let xd = bundle::manifest_for(&input(true), bundle::Target::Linux(Arch::X64));
        assert_eq!(image_tag(&xd), "ge-demo:012345678-dirty-amd64");
        assert_eq!(
            image_tarball_name(&x),
            "ge-demo-012345678-linux-x64.image.tar.gz"
        );
        // A manifest without `platform` (written before this plan) is arm64.
        assert_eq!(arch_of(&json!({"commit": COMMIT})), Arch::Arm64);
    }

    #[test]
    fn the_q2_paths_and_build_command_follow_the_arch() {
        let (bin, info) = q2_paths(Path::new("/r"), Arch::X64);
        assert_eq!(bin, Path::new("/r").join("target/linux-x64/q2"));
        assert_eq!(
            info,
            Path::new("/r").join("target/linux-x64/q2.build-info.json")
        );
        let (bin, _) = q2_paths(Path::new("/r"), Arch::Arm64);
        assert_eq!(bin, Path::new("/r").join("target/linux-arm64/q2"));
        assert_eq!(
            build_q2_args(Arch::X64),
            [
                "vscode-sync-experiment/demo/image/build-q2.sh",
                "--arch",
                "x64"
            ]
        );
        let e = check_q2_build_info(&json!({}), COMMIT, Arch::X64)
            .unwrap_err()
            .to_string();
        assert!(e.contains("target/linux-x64/q2.build-info.json"), "{e}");
        let other = json!({"commit": "ffffffffffffffffffffffffffffffffffffffff"});
        let e = check_q2_build_info(&other, COMMIT, Arch::X64)
            .unwrap_err()
            .to_string();
        assert!(e.contains("target/linux-x64/q2"), "{e}");
        assert!(e.contains("--arch x64"), "{e}");
    }

    #[test]
    fn each_arch_stages_into_its_own_default_directory() {
        assert_eq!(
            default_out_dir(Path::new("/r"), Arch::Arm64),
            Path::new("/r").join("target/ge-demo-image")
        );
        assert_eq!(
            default_out_dir(Path::new("/r"), Arch::X64),
            Path::new("/r").join("target/ge-demo-image-x64")
        );
    }

    #[test]
    fn the_x64_notes_say_x86_64_and_the_arm64_notes_still_say_arm64() {
        let x = image_notes(
            &bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::X64)),
            None,
        );
        assert!(!x.contains("{{"), "unfilled placeholder: {x}");
        assert!(x.contains("x86_64 hosts only"), "{x}");
        assert!(!x.contains("arm64 hosts only"), "{x}");
        assert!(
            x.contains("shasum -a 256 -c ge-demo-012345678-linux-x64.image.tar.gz.sha256"),
            "{x}"
        );
        assert!(
            x.contains("docker load < ge-demo-012345678-linux-x64.image.tar.gz"),
            "{x}"
        );
        assert!(
            x.contains("-p 127.0.0.1:6080:6080 ge-demo:012345678-amd64 stories"),
            "{x}"
        );
        assert!(
            !x.contains("Intel and x86_64 hosts are not supported"),
            "{x}"
        );
        let a = image_notes(
            &bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::Arm64)),
            None,
        );
        assert!(a.contains("arm64 hosts only"), "{a}");
        assert!(!a.contains("x86_64 hosts only"), "{a}");
    }

    #[test]
    fn the_x64_publish_commands_append_to_the_release_notes_instead_of_replacing_them() {
        let image_out = Path::new("/o/image-x64");
        let bundle_out = Path::new("/o/bundle");
        let text = publish_commands(Arch::X64, "t.image.tar.gz", image_out, bundle_out);
        assert!(text.contains("gh release upload <tag> "), "{text}");
        assert!(text.contains("gh release view <tag>"), "{text}");
        assert!(text.contains("--json body"), "{text}");
        let combined = image_out.join("COMBINED-NOTES.md").display().to_string();
        assert!(
            text.contains(&format!("gh release edit <tag> --notes-file {combined}")),
            "{text}"
        );
        // Not the arm64 form, which starts from the bundle's notes.
        assert!(!text.contains("RELEASE-NOTES.md"), "{text}");
    }

    #[test]
    fn the_dockerfile_has_no_hard_coded_architecture_outside_comments() {
        for (n, line) in DOCKERFILE_TEXT.lines().enumerate() {
            if line.trim_start().starts_with('#') {
                continue;
            }
            let l = line.to_ascii_lowercase();
            for bad in [
                "arm64",
                "aarch64",
                "targetarch",
                "amd64",
                "x86_64",
                "linux-x64",
            ] {
                // The `case` arms that map `dpkg --print-architecture` to a download's name are the one
                // place the names appear.
                if l.contains(bad) {
                    let t = l.trim_start();
                    assert!(
                        t.starts_with("arm64)") || t.starts_with("amd64)"),
                        "line {}: `{line}` hard-codes an architecture outside a dpkg case arm",
                        n + 1
                    );
                }
            }
        }
    }

    #[test]
    fn each_arch_specific_download_in_the_dockerfile_is_derived_from_dpkg() {
        let runs = dockerfile_run_instructions(DOCKERFILE_TEXT);
        for (needle, what) in [
            ("nodejs.org/dist", "the Node download"),
            ("A2-ai/rv/releases", "the rv download"),
        ] {
            let run = runs
                .iter()
                .find(|r| r.contains(needle))
                .unwrap_or_else(|| panic!("no RUN instruction fetches {what} ({needle})"));
            assert!(
                run.contains("dpkg --print-architecture"),
                "{what} must derive its architecture from `dpkg --print-architecture`: {run}"
            );
            assert!(
                !run.contains("TARGETARCH"),
                "the legacy builder does not set TARGETARCH: {run}"
            );
        }
    }

    #[test]
    fn the_run_instruction_joiner_follows_continuations_and_skips_comments() {
        let text = "# c\nRUN a \\\n && b\n# note\nRUN c\nENV X=1\n";
        assert_eq!(
            dockerfile_run_instructions(text),
            vec!["a && b".to_string(), "c".to_string()]
        );
    }

    // ---- plan 5.5: tarball, checksum, notes, registry route ----

    #[test]
    fn the_tarball_name_carries_the_commit_and_platform() {
        let m = bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::Arm64));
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
    fn the_registry_refs_are_suffixed_per_arch_and_the_joined_ref_is_not() {
        // Plan 6.3 (decided by the owner): both per-architecture tags carry a suffix, and the unsuffixed
        // `<commit>` is the joined manifest only.
        let m = bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::Arm64));
        assert_eq!(
            registry_ref(&m, None),
            "ghcr.io/quarto-dev/git-epochs-demo:012345678-arm64"
        );
        let d = bundle::manifest_for(&input(true), bundle::Target::Linux(Arch::Arm64));
        assert_eq!(
            registry_ref(&d, None),
            "ghcr.io/quarto-dev/git-epochs-demo:012345678-dirty-arm64"
        );
        assert_eq!(
            registry_ref(&m, Some("ghcr.io/someone/git-epochs-demo")),
            "ghcr.io/someone/git-epochs-demo:012345678-arm64"
        );
        let x = bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::X64));
        assert_eq!(
            registry_ref(&x, None),
            "ghcr.io/quarto-dev/git-epochs-demo:012345678-amd64"
        );
        // The joined ref is the same for both architectures.
        assert_eq!(
            registry_joined_ref(&m, None),
            "ghcr.io/quarto-dev/git-epochs-demo:012345678"
        );
        assert_eq!(registry_joined_ref(&m, None), registry_joined_ref(&x, None));
        assert_eq!(
            registry_joined_ref(&d, None),
            "ghcr.io/quarto-dev/git-epochs-demo:012345678-dirty"
        );
    }

    #[test]
    fn the_registry_commands_tag_log_in_and_push_and_nothing_runs_them() {
        let text = registry_commands(
            "ge-demo:012345678",
            "ghcr.io/quarto-dev/git-epochs-demo:012345678-arm64",
            "ghcr.io/quarto-dev/git-epochs-demo:012345678",
        );
        assert!(text.contains("docker login ghcr.io"), "{text}");
        assert!(text.contains("write:packages"), "{text}");
        assert!(
            text.contains(
                "docker tag ge-demo:012345678 ghcr.io/quarto-dev/git-epochs-demo:012345678-arm64\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("docker push ghcr.io/quarto-dev/git-epochs-demo:012345678-arm64\n"),
            "{text}"
        );
        // Nothing pushes the unsuffixed name: it belongs to the joined manifest.
        assert!(
            !text.contains("docker push ghcr.io/quarto-dev/git-epochs-demo:012345678\n"),
            "{text}"
        );
        // The line that joins the two architectures under the unsuffixed tag.
        let r = "ghcr.io/quarto-dev/git-epochs-demo:012345678";
        assert!(
            text.contains(&format!(
                "docker buildx imagetools create -t {r} {r}-arm64 {r}-amd64\n"
            )),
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
        let m = bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::Arm64));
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
            &bundle::manifest_for(&input(false), bundle::Target::Linux(Arch::Arm64)),
            None,
        );
        assert!(!clean.contains("uncommitted"), "{clean}");
        let dirty = image_notes(
            &bundle::manifest_for(&input(true), bundle::Target::Linux(Arch::Arm64)),
            None,
        );
        assert!(dirty.contains("uncommitted"), "{dirty}");
    }

    #[test]
    fn the_publish_commands_use_the_tag_placeholder_and_joined_paths() {
        let image_out = Path::new("/o/image");
        let bundle_out = Path::new("/o/bundle");
        let text = publish_commands(Arch::Arm64, "t.image.tar.gz", image_out, bundle_out);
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
