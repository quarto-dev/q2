/*
 * stage/stages/tex_compile/context.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * Plan 7.3 of the TeX output epic: the ConTeXt-engine PDF.
 */

//! The single `context` run of `format: pdf` with `pdf-engine: context`.
//!
//! Quarto 1's recipe (`output-tex.ts:173-228` at `v1.11.6`) runs
//! `context <file> <pdf-engine-opts> --purgeall --batchmode` once, with the document's directory
//! as the working directory, and returns `<stem>.pdf` beside the `.tex`. There is no template
//! tree, no fixup, no driver loop and no auto-install: ConTeXt runs its own passes. q2 keeps the
//! recipe and routes it through the same lock and [`QuartoExec`] adapter as the LaTeX compile
//! (plan 6.7), so a superseding edit cancels the run and one deadline covers it, measured from
//! the moment the lock is held.
//!
//! **Binary discovery.** Quarto 1 looks for `context` on `PATH` only. q2 does the same first, and
//! then falls back to the TinyTeX (or other TeX distribution) `bin` directory the `tinytex`
//! crate locates, so a machine whose TinyTeX is not on `PATH` still builds, as it does for the
//! LaTeX engines (plan 6.4). When neither has `context` the bare name is run, so the failure is
//! the operating system's "not found" and the error says which program was missing.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use tinytex::{CommandSpec, Exec};

use super::compile_lock::CompileLock;
use super::exec_adapter::{QuartoExec, StopReason, begin_compile};
use super::progress::TexProgress;
use crate::stage::Cancellation;

/// The flags every run ends with (`output-tex.ts:198-228`).
const TRAILING_FLAGS: [&str; 2] = ["--purgeall", "--batchmode"];

/// Why the ConTeXt run did not produce a PDF.
#[derive(Debug)]
pub(super) enum ContextError {
    /// The render was cancelled, or its whole-compile budget ran out.
    Stopped(StopReason),
    /// The program could not be started because it does not exist.
    NotFound(PathBuf),
    /// `context` ran and failed; `output` is the tail of what it printed.
    Failed { code: Option<i32>, output: String },
    /// `context` reported success but `<stem>.pdf` is not there.
    NoPdf(PathBuf),
    /// Any other failure to run the process.
    Io(io::Error),
}

/// The arguments: the input file name, then the document's engine options, then
/// `--purgeall --batchmode`.
pub(super) fn args(input: &OsStr, engine_args: &[String]) -> Vec<OsString> {
    let mut out = vec![input.to_os_string()];
    out.extend(engine_args.iter().map(OsString::from));
    out.extend(TRAILING_FLAGS.iter().map(OsString::from));
    out
}

/// The file name of the `context` launcher on this platform, as found on disk.
fn launcher_in(dir: &Path) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["context.exe", "context.bat", "context.cmd"]
    } else {
        &["context"]
    };
    names
        .iter()
        .map(|name| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

#[cfg(unix)]
fn is_executable(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    file.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(file: &Path) -> bool {
    file.is_file()
}

/// The program to run: `context` from `PATH`, else the one in the distribution's `bin_dir`.
pub(super) fn program(path: Option<&OsStr>, dist_bin: Option<&Path>) -> CommandSpec {
    let on_path = path
        .into_iter()
        .flat_map(std::env::split_paths)
        .any(|dir| launcher_in(&dir).is_some());
    if !on_path
        && let Some(bin) = dist_bin
        && let Some(launcher) = launcher_in(bin)
    {
        // The launcher is a script that finds `mtxrun` and the TeX binaries through `PATH`, so the
        // distribution's directory leads it for this run, as `Distribution::command` does.
        let mut spec = CommandSpec::new(launcher);
        let mut dirs = vec![bin.to_path_buf()];
        dirs.extend(path.into_iter().flat_map(std::env::split_paths));
        if let Ok(joined) = std::env::join_paths(dirs) {
            spec.env.push(("PATH".into(), joined));
        }
        return spec;
    }
    CommandSpec::new("context")
}

/// The program as the stage runs it: `context` from `PATH` or from the distribution the
/// `tinytex` crate locates (filesystem lookups only; nothing is spawned).
pub(super) fn locate_program() -> Result<CommandSpec, tinytex::detect::DetectError> {
    locate_program_for(&tinytex::Config::from_env())
}

/// [`locate_program`] under `config`.
fn locate_program_for(
    config: &tinytex::Config,
) -> Result<CommandSpec, tinytex::detect::DetectError> {
    let dist = tinytex::detect::find(config)?;
    Ok(program(
        std::env::var_os("PATH").as_deref(),
        dist.as_ref().map(|d| d.bin_dir.as_path()),
    ))
}

/// `program` with the recipe's arguments, run from the `.tex` file's directory.
pub(super) fn command(
    mut program: CommandSpec,
    tex_path: &Path,
    engine_args: &[String],
) -> CommandSpec {
    let dir = tex_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = tex_path.file_name().unwrap_or(tex_path.as_os_str());
    program.args = args(name, engine_args);
    program.cwd = Some(dir.to_path_buf());
    program
}

/// Where the run leaves the PDF: `<stem>.pdf` beside the `.tex`.
pub(super) fn pdf_path(tex_path: &Path) -> PathBuf {
    tex_path.with_extension("pdf")
}

/// The last lines of what `context` printed (it prints to stdout, and the log has the rest).
fn output_tail(out: &Output) -> String {
    const LINES: usize = 25;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(LINES)..].join("\n")
}

/// Run `spec` under the compile lock and the render's cancellation and deadline.
pub(super) fn run(
    lock: &CompileLock,
    cancellation: &Cancellation,
    budget: Option<Duration>,
    progress: &dyn Fn(TexProgress),
    spec: &CommandSpec,
    pdf: &Path,
) -> Result<PathBuf, ContextError> {
    let (_guard, exec) = begin_compile(lock, cancellation, budget, progress)
        .map_err(|_| ContextError::Stopped(StopReason::Cancelled))?;
    run_held(&exec, spec, pdf)
}

/// The run itself, with the lock held and the clock started.
fn run_held(exec: &QuartoExec, spec: &CommandSpec, pdf: &Path) -> Result<PathBuf, ContextError> {
    match exec.run(spec) {
        Err(e) => Err(match exec.stop_reason() {
            Some(reason) => ContextError::Stopped(reason),
            None if e.kind() == io::ErrorKind::NotFound => {
                ContextError::NotFound(spec.program.clone())
            }
            None => ContextError::Io(e),
        }),
        Ok(out) if !out.status.success() => Err(ContextError::Failed {
            code: out.status.code(),
            output: output_tail(&out),
        }),
        Ok(_) if pdf.is_file() => Ok(pdf.to_path_buf()),
        Ok(_) => Err(ContextError::NoPdf(pdf.to_path_buf())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn strings(v: &[OsString]) -> Vec<String> {
        v.iter().map(|s| s.to_string_lossy().into_owned()).collect()
    }

    /// Quarto 1's order: the input, the engine options, then `--purgeall --batchmode`.
    /// An invalid `TINYTEX_DIR` is the render's error, not a `context` from `PATH`
    /// (robustness plan, Phase 4's q2 half).
    #[test]
    fn an_invalid_install_dir_is_an_error() {
        let tmp = tempfile::TempDir::new().unwrap();
        let mut config = tinytex::Config::default();
        config.install_dir = Some(tmp.path().join("no-such-tinytex"));
        let err = locate_program_for(&config).unwrap_err();
        assert!(
            matches!(err, tinytex::detect::DetectError::InvalidSetting { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn the_arguments_are_the_input_the_options_then_the_trailing_flags() {
        assert_eq!(
            strings(&args(OsStr::new("doc.tex"), &[])),
            ["doc.tex", "--purgeall", "--batchmode"]
        );
        let opts = vec!["--synctex".to_string(), "--mode=draft".to_string()];
        assert_eq!(
            strings(&args(OsStr::new("my-doc.tex"), &opts)),
            [
                "my-doc.tex",
                "--synctex",
                "--mode=draft",
                "--purgeall",
                "--batchmode"
            ]
        );
    }

    /// The input is the file name and the working directory is the document's directory, so the
    /// PDF lands beside the `.tex`, where Quarto 1's recipe returns it.
    #[test]
    fn the_command_runs_in_the_documents_directory_on_the_file_name() {
        let tex = Path::new("/work/proj/sub/doc.tex");
        let spec = command(CommandSpec::new("context"), tex, &[]);
        assert_eq!(spec.cwd.as_deref(), Some(Path::new("/work/proj/sub")));
        assert_eq!(strings(&spec.args)[0], "doc.tex");
        assert_eq!(spec.program, PathBuf::from("context"));
        assert!(!spec.changes_installation);
        assert_eq!(pdf_path(tex), PathBuf::from("/work/proj/sub/doc.pdf"));
        // Only the last extension is replaced, so a dotted stem keeps its dots.
        assert_eq!(
            pdf_path(Path::new("/w/my.doc.tex")),
            PathBuf::from("/w/my.doc.pdf")
        );
    }

    fn touch_executable(dir: &Path, name: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let file = dir.join(if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        });
        std::fs::write(&file, "").unwrap();
        make_executable(&file);
    }

    #[cfg(unix)]
    fn make_executable(file: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(not(unix))]
    fn make_executable(_file: &Path) {}

    /// `context` on `PATH` is the bare name (Quarto 1); the distribution's `bin` directory is
    /// the fallback and is put in front of `PATH` for the run; neither gives the bare name.
    #[test]
    fn the_program_comes_from_path_then_the_distribution_then_the_bare_name() {
        let on_path = tempfile::tempdir().unwrap();
        let dist = tempfile::tempdir().unwrap();
        touch_executable(on_path.path(), "context");
        touch_executable(dist.path(), "context");
        let path_var = std::env::join_paths([on_path.path()]).unwrap();

        let spec = program(Some(&path_var), Some(dist.path()));
        assert_eq!(spec.program, PathBuf::from("context"), "PATH wins");

        let empty = tempfile::tempdir().unwrap();
        let no_context = std::env::join_paths([empty.path()]).unwrap();
        let spec = program(Some(&no_context), Some(dist.path()));
        assert!(spec.program.starts_with(dist.path()), "{spec:?}");
        let path_env = spec
            .env
            .iter()
            .find(|(k, _)| k == "PATH")
            .map(|(_, v)| v.clone())
            .expect("the distribution's bin directory leads PATH");
        let first = std::env::split_paths(&path_env).next().unwrap();
        assert_eq!(first, dist.path());

        let bare = program(Some(&no_context), None);
        assert_eq!(bare.program, PathBuf::from("context"));
        assert!(bare.env.is_empty());
        // A distribution without `context` is not a fallback.
        let bare = program(None, Some(empty.path()));
        assert_eq!(bare.program, PathBuf::from("context"));
    }

    // The process tests need a fake `context`: a shell script. They run on Unix; the argument,
    // directory and discovery logic above is portable and tested everywhere.
    #[cfg(unix)]
    fn script(dir: &Path, body: &str) -> CommandSpec {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("fake-context");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        CommandSpec::new(path)
    }

    #[cfg(unix)]
    fn quiet(_: TexProgress) {}

    #[cfg(unix)]
    #[test]
    fn a_successful_run_returns_the_pdf_and_saw_the_recipes_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        std::fs::write(&tex, "\\starttext x \\stoptext").unwrap();
        let spec = command(
            script(
                dir.path(),
                "printf '%s\\n' \"$@\" > args.txt; pwd > cwd.txt; echo pdf > doc.pdf",
            ),
            &tex,
            &["--synctex".to_string()],
        );
        let pdf = run(
            &CompileLock::new(),
            &Cancellation::new(),
            None,
            &quiet,
            &spec,
            &pdf_path(&tex),
        )
        .unwrap();
        assert_eq!(pdf, dir.path().join("doc.pdf"));
        let seen = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
        assert_eq!(
            seen.lines().collect::<Vec<_>>(),
            ["doc.tex", "--synctex", "--purgeall", "--batchmode"]
        );
        let cwd = std::fs::read_to_string(dir.path().join("cwd.txt")).unwrap();
        assert_eq!(
            Path::new(cwd.trim()).canonicalize().unwrap(),
            dir.path().canonicalize().unwrap()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_run_reports_the_status_and_the_tail_of_the_output() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        let spec = command(
            script(
                dir.path(),
                "echo 'tex error: undefined control sequence'; exit 1",
            ),
            &tex,
            &[],
        );
        let err = run(
            &CompileLock::new(),
            &Cancellation::new(),
            None,
            &quiet,
            &spec,
            &pdf_path(&tex),
        )
        .unwrap_err();
        match err {
            ContextError::Failed { code, output } => {
                assert_eq!(code, Some(1));
                assert!(output.contains("undefined control sequence"), "{output}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn success_without_a_pdf_is_its_own_error() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        let spec = command(script(dir.path(), "exit 0"), &tex, &[]);
        let err = run(
            &CompileLock::new(),
            &Cancellation::new(),
            None,
            &quiet,
            &spec,
            &pdf_path(&tex),
        )
        .unwrap_err();
        assert!(matches!(err, ContextError::NoPdf(_)), "{err:?}");
    }

    #[test]
    fn a_missing_program_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        let spec = command(
            CommandSpec::new(dir.path().join("no-such-context")),
            &tex,
            &[],
        );
        let err = run(
            &CompileLock::new(),
            &Cancellation::new(),
            None,
            &|_| {},
            &spec,
            &pdf_path(&tex),
        )
        .unwrap_err();
        assert!(matches!(err, ContextError::NotFound(_)), "{err:?}");
    }

    /// The run command for `tex`, made to sleep `secs` seconds (a script on Unix, `ping` on
    /// Windows). `command` replaces the program's arguments with the recipe's, so on Windows the
    /// ping arguments are set after it; otherwise `ping` would take `doc.tex` as its host.
    fn sleeping(dir: &Path, secs: &str, tex: &Path) -> CommandSpec {
        #[cfg(unix)]
        {
            command(script(dir, &format!("sleep {secs}")), tex, &[])
        }
        #[cfg(not(unix))]
        {
            let _ = dir;
            let n = secs.parse::<f64>().unwrap_or(1.0).ceil() as u32 + 1;
            let mut spec = command(CommandSpec::new("ping"), tex, &[]);
            spec.args = vec!["-n".into(), n.to_string().into(), "127.0.0.1".into()];
            spec
        }
    }

    /// The run takes the compile lock: while another build holds it the run waits (and reports
    /// `Waiting` once, then `Resumed`), and it starts when the lock is released.
    #[cfg(unix)]
    #[test]
    fn the_run_waits_for_the_compile_lock() {
        use std::sync::Mutex;
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        let spec = command(script(dir.path(), "echo pdf > doc.pdf"), &tex, &[]);
        let lock = CompileLock::new();
        let cancel = Cancellation::new();
        let seen = Mutex::new(Vec::new());
        let guard = lock.acquire(&cancel, || {}).unwrap();
        let result = std::thread::scope(|s| {
            let handle = s.spawn(|| {
                run(
                    &lock,
                    &cancel,
                    None,
                    &|p| seen.lock().unwrap().push(p),
                    &spec,
                    &pdf_path(&tex),
                )
            });
            std::thread::sleep(Duration::from_millis(200));
            assert!(!dir.path().join("doc.pdf").exists(), "ran without the lock");
            drop(guard);
            handle.join().unwrap()
        });
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            *seen.lock().unwrap(),
            vec![TexProgress::Waiting, TexProgress::Resumed]
        );
    }

    /// The deadline is measured from the start of the run, after the lock is held: a wait for
    /// another build does not spend the budget.
    #[cfg(unix)]
    #[test]
    fn the_budget_starts_when_the_lock_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        let spec = command(
            script(dir.path(), "sleep 0.1; echo pdf > doc.pdf"),
            &tex,
            &[],
        );
        let lock = CompileLock::new();
        let cancel = Cancellation::new();
        let guard = lock.acquire(&cancel, || {}).unwrap();
        let result = std::thread::scope(|s| {
            let handle = s.spawn(|| {
                run(
                    &lock,
                    &cancel,
                    Some(Duration::from_millis(1500)),
                    &|_| {},
                    &spec,
                    &pdf_path(&tex),
                )
            });
            std::thread::sleep(Duration::from_millis(1600));
            drop(guard);
            handle.join().unwrap()
        });
        assert!(result.is_ok(), "waiting spent the budget: {result:?}");
    }

    #[test]
    fn a_run_past_the_budget_is_stopped_as_timed_out() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        let spec = sleeping(dir.path(), "5", &tex);
        let started = Instant::now();
        let err = run(
            &CompileLock::new(),
            &Cancellation::new(),
            Some(Duration::from_millis(300)),
            &|_| {},
            &spec,
            &pdf_path(&tex),
        )
        .unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(4), "not killed");
        assert!(
            matches!(err, ContextError::Stopped(StopReason::TimedOut)),
            "{err:?}"
        );
    }

    /// A cancel ends the run as cancelled through the adapter, killing the child; a cancel
    /// while waiting for the lock ends it as cancelled too.
    #[test]
    fn a_cancel_ends_the_run_as_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        let spec = sleeping(dir.path(), "5", &tex);
        let cancel = Cancellation::new();
        let started = Instant::now();
        let err = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                cancel.cancel();
            });
            run(
                &CompileLock::new(),
                &cancel,
                None,
                &|_| {},
                &spec,
                &pdf_path(&tex),
            )
            .unwrap_err()
        });
        assert!(started.elapsed() < Duration::from_secs(4), "not killed");
        assert!(
            matches!(err, ContextError::Stopped(StopReason::Cancelled)),
            "{err:?}"
        );

        let lock = CompileLock::new();
        let cancel = Cancellation::new();
        let _held = lock.acquire(&cancel, || {}).unwrap();
        let err = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                cancel.cancel();
            });
            run(&lock, &cancel, None, &|_| {}, &spec, &pdf_path(&tex)).unwrap_err()
        });
        assert!(
            matches!(err, ContextError::Stopped(StopReason::Cancelled)),
            "{err:?}"
        );
    }
}
