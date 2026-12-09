//! bd-hxhnnlzs: `q2 render` must not orphan Jupyter kernels. Before
//! this fix, every render of a jupyter document left its kernel
//! running forever (reparented to PID 1, ~6 listening sockets, stale
//! `kernel-*.json` in the Jupyter runtime dir) because the kernel
//! daemon lives in a process-global static whose sessions are never
//! shut down and never dropped.
//!
//! This drives the real `q2` binary the way a user would, isolating
//! kernel connection files via `JUPYTER_RUNTIME_DIR` (honored by
//! `jupyter_zmq_client::dirs::runtime_dir()`). A watcher thread records each
//! kernel's ports while the render runs; after the process exits the
//! test asserts every observed kernel is dead and its connection file
//! removed.
//!
//! The project fixture has TWO python documents in the same directory
//! on purpose: each document runs on its own kernel (bd-i7yz08uh — before
//! that fix they shared one). Each document prints its kernel's PID, and
//! the two must differ. The watcher can see more than two connection files:
//! a kernel start that loses a port is retried on fresh ports (bd-e87d5tmn),
//! and its file is recorded too (bd-wgk39nz9). Every observed kernel must be
//! shut down by the time the render exits.
//!
//! Skips when the jupyter engine isn't installed — same gating as the
//! quarto-core engine tests — or when no `python3` kernelspec is
//! registered (e.g. an R/Julia-only jupyter install, bd-ce4fftg8).

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(crate) fn jupyter_available() -> bool {
    quarto_core::engine::EngineRegistry::default()
        .get("jupyter")
        .is_some_and(|e| e.is_available())
}

/// The fixture renders `{python}` cells, which resolve to the
/// `python3` kernelspec. A working jupyter without a registered
/// `python3` kernel (an R/Julia-only install is legitimate) must
/// skip, not fail (bd-ce4fftg8); any other discovery error fails the
/// test. The error message names the kernel, the searched dirs, and
/// the kernels that *were* found.
pub(crate) fn python3_kernel_available() -> bool {
    // find_kernelspec is async and jupyter-zmq-client's `jupyter --paths`
    // probe needs a Tokio reactor; pollster provides none. This test
    // is deliberately not #[tokio::test], so build a short-lived
    // current-thread runtime for the probe (same pattern as
    // KernelSession::shutdown_blocking).
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime for kernelspec probe");
    match rt.block_on(quarto_core::engine::jupyter::find_kernelspec("python3")) {
        Ok(_) => true,
        Err(e @ quarto_core::engine::jupyter::JupyterError::KernelspecNotFound { .. }) => {
            eprintln!("Skipping test: {e}");
            false
        }
        Err(e) => panic!("kernelspec discovery failed: {e}"),
    }
}

/// Ports recorded from one observed `kernel-*.json` connection file.
#[derive(Debug, Clone)]
struct ObservedKernel {
    file_name: String,
    shell_port: u16,
    control_port: u16,
}

/// Poll `dir` for `kernel-*.json` files until `stop` is set, recording
/// each distinct file's ports. A partially-written file simply fails
/// to parse and retries on the next tick.
fn watch_connection_files(
    dir: PathBuf,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<Vec<ObservedKernel>> {
    std::thread::spawn(move || {
        let mut seen: Vec<ObservedKernel> = Vec::new();
        while !stop.load(Ordering::Relaxed) {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !(name.starts_with("kernel-") && name.ends_with(".json")) {
                        continue;
                    }
                    if seen.iter().any(|k| k.file_name == name) {
                        continue;
                    }
                    let Ok(text) = std::fs::read_to_string(entry.path()) else {
                        continue;
                    };
                    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
                        continue;
                    };
                    let port = |key: &str| {
                        json.get(key)
                            .and_then(|v| v.as_u64())
                            .map_or(0, |p| p as u16)
                    };
                    let (shell_port, control_port) = (port("shell_port"), port("control_port"));
                    if shell_port != 0 && control_port != 0 {
                        seen.push(ObservedKernel {
                            file_name: name,
                            shell_port,
                            control_port,
                        });
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        seen
    })
}

/// True while something accepts TCP connections on `port`.
fn port_is_open(port: u16) -> bool {
    TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(250)).is_ok()
}

/// Wait (bounded) for a teardown condition; returns whether it held.
fn eventually(deadline: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if cond() {
            return true;
        }
        if start.elapsed() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn remaining_connection_files(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("kernel-") && n.ends_with(".json"))
                .collect()
        })
        .unwrap_or_default()
}

/// What one `q2 render` of the two-document fixture left behind.
struct Rendered {
    _dir: tempfile::TempDir,
    project_dir: PathBuf,
    runtime_dir: PathBuf,
    output: std::process::Output,
    observed: Vec<ObservedKernel>,
}

/// Render a project with two python documents under a private
/// `JUPYTER_RUNTIME_DIR`, recording every kernel connection file that
/// appears while the render runs. `jupyter_path`, when given, is put on
/// `JUPYTER_PATH` for the render, so a kernelspec there shadows the
/// installed `python3`.
fn render_two_python_documents(jupyter_path: Option<&Path>) -> Rendered {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("proj");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("_quarto.yml"),
        "project:\n  type: website\n",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("a.qmd"),
        "---\ntitle: a\nengine: jupyter\n---\n\n```{python}\nimport os\nprint(\"doc-a \" + \"pid=\" + str(os.getpid()))\n```\n",
    )
    .unwrap();
    std::fs::write(
        project_dir.join("b.qmd"),
        "---\ntitle: b\nengine: jupyter\n---\n\n```{python}\nimport os\nprint(\"doc-b \" + \"pid=\" + str(os.getpid()))\n```\n",
    )
    .unwrap();

    let runtime_dir = dir.path().join("jupyter-runtime");
    std::fs::create_dir_all(&runtime_dir).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let watcher = watch_connection_files(runtime_dir.clone(), stop.clone());

    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_q2"));
    command
        .arg("render")
        .arg(&project_dir)
        .env("JUPYTER_RUNTIME_DIR", &runtime_dir);
    if let Some(jupyter_path) = jupyter_path {
        command.env("JUPYTER_PATH", jupyter_path);
    }
    let output = command.output().expect("q2 render runs");

    stop.store(true, Ordering::Relaxed);
    let observed = watcher.join().unwrap();

    Rendered {
        _dir: dir,
        project_dir,
        runtime_dir,
        output,
        observed,
    }
}

/// The render succeeded, each document ran on its own kernel, and every
/// kernel it started is gone.
fn assert_no_kernel_left_behind(r: &Rendered) {
    assert!(
        r.output.status.success(),
        "q2 render failed.\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&r.output.stdout),
        String::from_utf8_lossy(&r.output.stderr),
    );
    // Both documents actually executed their cells; each printed the PID
    // of the kernel that ran it. The cell builds its marker by
    // concatenation, so the echoed source never matches it.
    let pid = |doc: &str, needle: &str| -> u32 {
        let html = std::fs::read_to_string(r.project_dir.join("_site").join(doc))
            .expect("rendered output");
        let at = html
            .find(needle)
            .unwrap_or_else(|| panic!("{doc} contains executed output"));
        html[at + needle.len()..]
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|digits| digits.parse().ok())
            .unwrap_or_else(|| panic!("{doc} prints its kernel's PID after {needle:?}"))
    };
    let (pid_a, pid_b) = (pid("a.html", "doc-a pid="), pid("b.html", "doc-b pid="));

    // bd-i7yz08uh: one kernel per document, never one shared by the two
    // documents (which let their cells and globals mix). Ask the kernels
    // themselves rather than counting connection files: a start retried
    // after a port conflict (bd-e87d5tmn) writes a file for a kernel that
    // never served a document (bd-wgk39nz9).
    assert_ne!(
        pid_a, pid_b,
        "both documents ran on one kernel; connection files observed: {:?}",
        r.observed
    );
    // The watcher saw at least the two kernels that served, so the
    // teardown checks below cover them.
    assert!(
        r.observed.len() >= 2,
        "the watcher missed a kernel; observed: {:?}",
        r.observed
    );

    // bd-hxhnnlzs: after the q2 process exits, every kernel must be dead
    // and its connection file removed.
    for kernel in &r.observed {
        for (label, port) in [
            ("shell", kernel.shell_port),
            ("control", kernel.control_port),
        ] {
            assert!(
                eventually(Duration::from_secs(5), || !port_is_open(port)),
                "kernel {} still listening on {} port {} after q2 render exited — \
             the kernel process leaked (bd-hxhnnlzs)",
                kernel.file_name,
                label,
                port,
            );
        }
    }
    assert!(
        eventually(Duration::from_secs(5), || {
            remaining_connection_files(&r.runtime_dir).is_empty()
        }),
        "stale connection files left after q2 render exited: {:?} (bd-hxhnnlzs)",
        remaining_connection_files(&r.runtime_dir),
    );
}

#[test]
fn render_leaves_no_kernel_behind() {
    if !jupyter_available() {
        quarto_test::skip_allowed("jupyter", "Skipping test: jupyter not available");
        return;
    }
    if !python3_kernel_available() {
        return;
    }
    assert_no_kernel_left_behind(&render_two_python_documents(None));
}

/// Wraps the installed python3 kernel: the first launch prints what
/// ipykernel prints when a port it was handed is taken and exits, as a
/// kernel does when another socket wins the port between the daemon's
/// `peek_ports` and the kernel's bind (bd-e87d5tmn). Every later launch
/// runs the real kernel. Each launch appends a line to the counter file.
const PORT_CONFLICT_ONCE_PY: &str = r#"import os, subprocess, sys
counter, connection_file = sys.argv[1], sys.argv[2]
with open(counter, "a") as f:
    f.write("launch\n")
with open(counter) as f:
    launches = len(f.readlines())
if launches == 1:
    sys.stderr.write("zmq.error.ZMQError: Address already in use (addr='tcp://127.0.0.1:1')\n")
    sys.exit(1)
argv = [sys.executable, "-m", "ipykernel_launcher", "-f", connection_file]
if os.name == "posix":
    os.execv(sys.executable, argv)
sys.exit(subprocess.call(argv))
"#;

/// A start that loses a port and is retried on fresh ports (the daemon's
/// bounded retry, bd-e87d5tmn) writes a connection file for a kernel that
/// never served. That is a legitimate run, not a leaked or shared kernel:
/// the render must still succeed with one kernel per document and nothing
/// left behind (bd-wgk39nz9).
#[test]
fn a_kernel_start_retried_after_a_port_conflict_leaves_no_kernel_behind() {
    if !jupyter_available() {
        quarto_test::skip_allowed("jupyter", "Skipping test: jupyter not available");
        return;
    }
    if !python3_kernel_available() {
        return;
    }
    let real = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime for kernelspec probe")
        .block_on(quarto_core::engine::jupyter::find_kernelspec("python3"))
        .expect("python3 kernelspec");
    let python = real.spec.kernelspec.argv[0].clone();

    let shadow = tempfile::tempdir().unwrap();
    let spec_dir = shadow.path().join("kernels").join("python3");
    std::fs::create_dir_all(&spec_dir).unwrap();
    let wrapper = shadow.path().join("port_conflict_once.py");
    std::fs::write(&wrapper, PORT_CONFLICT_ONCE_PY).unwrap();
    let counter = shadow.path().join("launches.txt");
    let spec = serde_json::json!({
        "argv": [python, wrapper, counter, "{connection_file}"],
        "display_name": "Python 3 (port conflict once)",
        "language": "python",
    });
    std::fs::write(spec_dir.join("kernel.json"), spec.to_string()).unwrap();

    let rendered = render_two_python_documents(Some(shadow.path()));

    let launches = std::fs::read_to_string(&counter).unwrap_or_default();
    assert_eq!(
        launches.lines().count(),
        3,
        "one failed start and one kernel per document; stderr:\n{}",
        String::from_utf8_lossy(&rendered.output.stderr)
    );
    assert_no_kernel_left_behind(&rendered);
}
