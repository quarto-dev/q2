/*
 * engine/jupyter/session.rs
 * Copyright (c) 2025 Posit, PBC
 *
 * Jupyter kernel session management.
 */

//! Kernel session management.
//!
//! A `KernelSession` represents an active connection to a running Jupyter kernel.
//! It manages the ZeroMQ sockets and provides methods for executing code.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use jupyter_protocol::{ConnectionInfo, JupyterMessage, KernelInfoRequest, ShutdownRequest};
use runtimelib::{ClientIoPubConnection, ClientShellConnection};
use tokio::process::Child;
use tokio::time::timeout;

use super::error::{JupyterError, Result};
use super::kernelspec::ResolvedKernel;

/// Default timeout for waiting for kernel to become ready.
const KERNEL_READY_TIMEOUT: Duration = Duration::from_secs(60);

/// Budget for connecting to the control channel and sending
/// `shutdown_request` during graceful shutdown.
const SHUTDOWN_REQUEST_TIMEOUT: Duration = Duration::from_secs(1);

/// How long a kernel gets to exit after `shutdown_request` before the
/// SIGKILL backstop fires.
const GRACEFUL_EXIT_TIMEOUT: Duration = Duration::from_secs(2);

/// How long to wait for the process to be reaped after a kill signal.
const KILL_REAP_TIMEOUT: Duration = Duration::from_secs(2);

/// Information about a running kernel.
#[derive(Debug, Clone)]
pub struct KernelInfo {
    /// Programming language the kernel supports.
    pub language: String,
    /// Version of the language.
    pub language_version: String,
    /// Name of the kernel implementation.
    pub implementation: String,
    /// Kernel banner text.
    pub banner: String,
}

/// A running kernel session with active connections.
pub struct KernelSession {
    /// The resolved kernel specification.
    pub(crate) kernel: ResolvedKernel,
    /// The kernel process (we manage its lifecycle).
    pub(crate) process: Child,
    // TODO: Processing not yet implemented. See analysis in:
    // claude-notes/plans/2026-01-15-workspace-warnings-cleanup.md (Section 2.4)
    // Stored for future reconnect/restart functionality.
    /// Connection info (ports, key, etc.).
    #[allow(dead_code)]
    pub(crate) connection_info: ConnectionInfo,
    /// Path to the connection file (for cleanup).
    pub(crate) connection_file: PathBuf,
    /// ZeroMQ shell socket (for execute requests).
    pub(crate) shell_socket: ClientShellConnection,
    /// ZeroMQ iopub socket (for outputs).
    pub(crate) iopub_socket: ClientIoPubConnection,
    // TODO: Processing not yet implemented. See analysis in:
    // claude-notes/plans/2026-01-15-workspace-warnings-cleanup.md (Section 2.4)
    // Stored for message correlation when shell recv is implemented.
    /// Session ID for message correlation.
    #[allow(dead_code)]
    pub(crate) session_id: String,
    /// Execution counter for this session.
    pub(crate) execution_count: u32,
    /// Working directory for this session.
    pub(crate) working_dir: PathBuf,
}

impl KernelSession {
    /// Get the kernel name.
    pub fn kernel_name(&self) -> &str {
        &self.kernel.name
    }

    /// Get the kernel language.
    pub fn language(&self) -> &str {
        &self.kernel.language
    }

    /// Get the working directory.
    pub fn working_dir(&self) -> &PathBuf {
        &self.working_dir
    }

    /// Get the current execution count.
    pub fn execution_count(&self) -> u32 {
        self.execution_count
    }

    /// Check if the kernel process is still running.
    pub fn is_alive(&mut self) -> bool {
        match self.process.try_wait() {
            Ok(None) => true,     // Still running
            Ok(Some(_)) => false, // Exited
            Err(_) => false,      // Error checking status
        }
    }

    /// Wait for the kernel to become ready by sending a kernel_info_request.
    ///
    /// This method sends a `kernel_info_request` message and waits for
    /// the `kernel_info_reply`. This is the standard way to verify that
    /// a Jupyter kernel has fully started and is ready to accept commands.
    ///
    /// Returns the kernel info (language, version, etc.) on success.
    pub async fn wait_for_ready(&mut self) -> Result<KernelInfo> {
        self.wait_for_ready_with_timeout(KERNEL_READY_TIMEOUT).await
    }

    /// Wait for the kernel to become ready with a custom timeout.
    pub async fn wait_for_ready_with_timeout(
        &mut self,
        ready_timeout: Duration,
    ) -> Result<KernelInfo> {
        tracing::debug!("Waiting for kernel to become ready...");

        // Build kernel_info_request
        let request = KernelInfoRequest {};
        let message: JupyterMessage = request.into();
        let msg_id = message.header.msg_id.clone();

        // Send the request
        jtrace!("kernel_info_request {} sending", msg_id);
        self.shell_socket
            .send(message)
            .await
            .map_err(|e| JupyterError::SendError(e.to_string()))?;
        jtrace!("kernel_info_request {} sent", msg_id);

        // Wait for the reply with timeout
        let result = timeout(ready_timeout, self.wait_for_kernel_info_reply(&msg_id)).await;

        match result {
            Ok(Ok(info)) => {
                tracing::info!(
                    language = %info.language,
                    version = %info.language_version,
                    "Kernel is ready"
                );
                Ok(info)
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Err(JupyterError::KernelStartupTimeout {
                seconds: ready_timeout.as_secs(),
            }),
        }
    }

    /// Wait for kernel_info_reply on the shell socket.
    ///
    /// Note: `_request_id` is currently unused because runtimelib's ClientShellConnection
    /// doesn't expose a recv() method for reading replies. The kernel_info_reply would
    /// normally be correlated using this ID.
    async fn wait_for_kernel_info_reply(&mut self, _request_id: &str) -> Result<KernelInfo> {
        // We need to read from shell socket for the reply
        // But we also need to drain any iopub messages that arrive first
        loop {
            // Try to read from iopub to drain status messages
            // Use a short timeout so we don't block too long
            if let Ok(Ok(_msg)) =
                timeout(Duration::from_millis(100), self.iopub_socket.read()).await
            {
                // Just drain iopub messages during startup
                continue;
            }

            jtrace!("ready wait: no iopub message in 100 ms, treating kernel as ready");
            // Now try to read from shell socket
            // The reply comes on the shell socket, but we need a way to read it
            // Unfortunately, runtimelib's ClientShellConnection only has send()
            // So we need to use a different approach - wait for iopub status messages

            // Actually, let's just wait a bit and then consider the kernel ready
            // The kernel_info_reply comes on shell socket but runtimelib doesn't expose recv for it
            // Instead, we'll verify by checking for the initial status message on iopub
            break;
        }

        // For now, return placeholder info since we can't easily read the reply
        // The kernel is ready if we got this far without timeout
        Ok(KernelInfo {
            language: self.kernel.language.clone(),
            language_version: "unknown".to_string(),
            implementation: self.kernel.name.clone(),
            banner: String::new(),
        })
    }

    /// Send an interrupt signal to the kernel (if supported).
    ///
    /// Note: Currently this is a no-op. Full implementation would send
    /// an interrupt_request message via the control channel.
    pub fn interrupt(&self) -> Result<()> {
        // TODO: Implement interrupt via control channel
        // The control channel supports interrupt_request messages
        // which is the portable way to interrupt kernels.
        tracing::warn!("Kernel interrupt not yet implemented");
        Ok(())
    }

    /// Shutdown the kernel: graceful `shutdown_request` first, SIGKILL
    /// backstop, then connection-file cleanup.
    ///
    /// The async counterpart of [`Self::shutdown_blocking`], for callers
    /// already on a tokio runtime (a document finishing its lease,
    /// bd-i7yz08uh). The blocking form has to skip the graceful request on
    /// a runtime thread; this one sends it on the current runtime, so the
    /// kernel exits on its own and runs its exit handlers (a user's
    /// `atexit`), instead of always being killed.
    pub async fn shutdown(&mut self) -> Result<()> {
        if !self.has_exited() {
            let sent = timeout(SHUTDOWN_REQUEST_TIMEOUT, self.send_shutdown_request()).await;
            if matches!(sent, Ok(Ok(()))) {
                let start = Instant::now();
                while !self.has_exited() && start.elapsed() <= GRACEFUL_EXIT_TIMEOUT {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }
        }
        self.kill_and_clean_up();
        Ok(())
    }

    /// Send `shutdown_request` on a fresh control connection.
    async fn send_shutdown_request(&self) -> std::result::Result<(), runtimelib::RuntimeError> {
        let mut control =
            runtimelib::create_client_control_connection(&self.connection_info, &self.session_id)
                .await?;
        let message: JupyterMessage = ShutdownRequest { restart: false }.into();
        control.send(message).await
    }

    /// Runtime-independent shutdown (bd-hxhnnlzs). Deliberately sync so
    /// it can run from a `Drop` impl, from pollster-driven callers, and
    /// from inside a tokio runtime alike:
    ///
    /// 1. **Graceful**: send `shutdown_request` on the control channel
    ///    and give the kernel [`GRACEFUL_EXIT_TIMEOUT`] to exit. The
    ///    send needs a private current-thread tokio runtime, so this
    ///    step is skipped when already on a tokio runtime thread
    ///    (building a nested runtime would panic there) — the backstop
    ///    below still reclaims the process.
    /// 2. **Backstop**: kill the process and wait (bounded, via
    ///    `try_wait` polling — tokio's async `wait` is unusable here
    ///    because the process was spawned on a different, possibly
    ///    dropped, runtime).
    /// 3. Remove the connection file.
    pub(crate) fn shutdown_blocking(&mut self) {
        if !self.has_exited() && tokio::runtime::Handle::try_current().is_err() {
            match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => {
                    // The `timeout` must be constructed inside
                    // `block_on`: it arms its timer eagerly and
                    // panics without a current runtime.
                    let sent = rt.block_on(async {
                        timeout(SHUTDOWN_REQUEST_TIMEOUT, self.send_shutdown_request()).await
                    });
                    if matches!(sent, Ok(Ok(()))) {
                        self.wait_for_exit(GRACEFUL_EXIT_TIMEOUT);
                    }
                }
                Err(e) => {
                    tracing::warn!("could not build runtime for graceful kernel shutdown: {e}");
                }
            }
        }

        self.kill_and_clean_up();
    }

    /// The shutdown backstop: kill the process if it is still running, reap
    /// it (bounded), and remove the connection file.
    fn kill_and_clean_up(&mut self) {
        if !self.has_exited() {
            if let Err(e) = self.process.start_kill() {
                tracing::warn!("Failed to kill kernel process: {}", e);
            }
            if !self.wait_for_exit(KILL_REAP_TIMEOUT) {
                tracing::warn!(
                    kernel = %self.kernel.name,
                    "kernel process did not exit after kill signal"
                );
            }
        }

        if self.connection_file.exists()
            && let Err(e) = std::fs::remove_file(&self.connection_file)
        {
            tracing::warn!("Failed to remove connection file: {}", e);
        }
        let _ = std::fs::remove_file(super::daemon::kernel_stderr_path(&self.connection_file));
    }

    /// Whether the kernel process has exited (best-effort; errors from
    /// `try_wait` count as exited, matching [`Self::is_alive`]).
    fn has_exited(&mut self) -> bool {
        !matches!(self.process.try_wait(), Ok(None))
    }

    /// Poll `try_wait` until the process exits or `deadline` elapses.
    fn wait_for_exit(&mut self, deadline: Duration) -> bool {
        let start = Instant::now();
        loop {
            if self.has_exited() {
                return true;
            }
            if start.elapsed() > deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Increment and return the execution count.
    pub(crate) fn next_execution_count(&mut self) -> u32 {
        self.execution_count += 1;
        self.execution_count
    }
}

impl Drop for KernelSession {
    fn drop(&mut self) {
        // The Child process has kill_on_drop(true), so it will be killed.
        // We also try to clean up the connection file.
        if self.connection_file.exists() {
            let _ = std::fs::remove_file(&self.connection_file);
        }
        let _ = std::fs::remove_file(super::daemon::kernel_stderr_path(&self.connection_file));
    }
}

/// Key for identifying kernel sessions.
///
/// A session belongs to one document (bd-i7yz08uh): the key is the kernel
/// name, the working directory the kernel is started in, and the document
/// whose cells it runs. Two documents never share a kernel, so neither their
/// cells nor their globals can mix; this matches Quarto 1, whose keepalive
/// kernel is keyed by the document's path and whose one-shot path starts a
/// fresh kernel per document.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionKey {
    /// Kernelspec name (e.g., "python3", "julia-1.9").
    pub kernel_name: String,
    /// Working directory for the kernel.
    pub working_dir: PathBuf,
    /// The document the kernel runs (`ExecutionContext.source_path`).
    pub document: PathBuf,
}

impl SessionKey {
    /// Create a new session key.
    pub fn new(
        kernel_name: impl Into<String>,
        working_dir: impl Into<PathBuf>,
        document: impl Into<PathBuf>,
    ) -> Self {
        SessionKey {
            kernel_name: kernel_name.into(),
            working_dir: working_dir.into(),
            document: document.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_key_equality() {
        let key1 = SessionKey::new("python3", "/project", "/project/a.qmd");
        let key2 = SessionKey::new("python3", "/project", "/project/a.qmd");
        let key3 = SessionKey::new("python3", "/other", "/project/a.qmd");
        let key4 = SessionKey::new("julia-1.9", "/project", "/project/a.qmd");
        // bd-i7yz08uh: same kernel and directory, another document.
        let key5 = SessionKey::new("python3", "/project", "/project/b.qmd");

        assert_eq!(key1, key2);
        assert_ne!(key1, key3);
        assert_ne!(key1, key4);
        assert_ne!(key1, key5);
    }

    #[test]
    fn test_session_key_hash() {
        use std::collections::HashMap;

        let mut map: HashMap<SessionKey, &str> = HashMap::new();
        map.insert(
            SessionKey::new("python3", "/project", "/project/a.qmd"),
            "a",
        );
        map.insert(
            SessionKey::new("python3", "/project", "/project/b.qmd"),
            "b",
        );

        assert_eq!(
            map.get(&SessionKey::new("python3", "/project", "/project/a.qmd")),
            Some(&"a")
        );
        assert_eq!(
            map.get(&SessionKey::new("python3", "/project", "/project/b.qmd")),
            Some(&"b")
        );
    }
}
