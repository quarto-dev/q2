//! A [`SystemRuntime`] that forwards to another one and remembers which files
//! were read through it.
//!
//! Single-file preview uses it to learn what a render step depends on by
//! running the step itself, instead of re-implementing how the step finds its
//! files (see [`crate::config::resolve_single_file_deps`]).

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use quarto_system_runtime::{
    CacheEntryInfo, CommandOptions, CommandOutput, FetchPolicy, PathKind, PathMetadata,
    RuntimeResult, SassOutput, SystemRuntime, TempDir, XdgDirKind,
};

/// Forwards everything to `inner`; records each path whose read succeeded.
pub struct ReadRecorder {
    inner: Arc<dyn SystemRuntime>,
    reads: Mutex<BTreeSet<PathBuf>>,
}

impl ReadRecorder {
    pub fn new(inner: Arc<dyn SystemRuntime>) -> Self {
        Self {
            inner,
            reads: Mutex::new(BTreeSet::new()),
        }
    }

    /// The files read so far, as spelled by the reader.
    pub fn reads(&self) -> BTreeSet<PathBuf> {
        self.reads.lock().unwrap().clone()
    }

    fn record<T>(&self, path: &Path, result: RuntimeResult<T>) -> RuntimeResult<T> {
        if result.is_ok() {
            self.reads.lock().unwrap().insert(path.to_path_buf());
        }
        result
    }
}

#[async_trait::async_trait]
impl SystemRuntime for ReadRecorder {
    fn file_read(&self, path: &Path) -> RuntimeResult<Vec<u8>> {
        self.record(path, self.inner.file_read(path))
    }

    fn file_read_string(&self, path: &Path) -> RuntimeResult<String> {
        self.record(path, self.inner.file_read_string(path))
    }

    // Everything else forwards.

    fn path_exists(&self, path: &Path, kind: Option<PathKind>) -> RuntimeResult<bool> {
        self.inner.path_exists(path, kind)
    }

    fn is_file(&self, path: &Path) -> RuntimeResult<bool> {
        self.inner.is_file(path)
    }

    fn is_dir(&self, path: &Path) -> RuntimeResult<bool> {
        self.inner.is_dir(path)
    }

    fn path_metadata(&self, path: &Path) -> RuntimeResult<PathMetadata> {
        self.inner.path_metadata(path)
    }

    fn file_write(&self, path: &Path, contents: &[u8]) -> RuntimeResult<()> {
        self.inner.file_write(path, contents)
    }

    fn canonicalize(&self, path: &Path) -> RuntimeResult<PathBuf> {
        self.inner.canonicalize(path)
    }

    fn file_copy(&self, src: &Path, dst: &Path) -> RuntimeResult<()> {
        self.inner.file_copy(src, dst)
    }

    fn path_rename(&self, old: &Path, new: &Path) -> RuntimeResult<()> {
        self.inner.path_rename(old, new)
    }

    fn file_remove(&self, path: &Path) -> RuntimeResult<()> {
        self.inner.file_remove(path)
    }

    fn dir_create(&self, path: &Path, recursive: bool) -> RuntimeResult<()> {
        self.inner.dir_create(path, recursive)
    }

    fn dir_remove(&self, path: &Path, recursive: bool) -> RuntimeResult<()> {
        self.inner.dir_remove(path, recursive)
    }

    fn dir_list(&self, path: &Path) -> RuntimeResult<Vec<PathBuf>> {
        self.inner.dir_list(path)
    }

    fn cwd(&self) -> RuntimeResult<PathBuf> {
        self.inner.cwd()
    }

    fn temp_dir(&self, template: &str) -> RuntimeResult<TempDir> {
        self.inner.temp_dir(template)
    }

    fn exec_pipe(&self, command: &str, args: &[&str], stdin: &[u8]) -> RuntimeResult<Vec<u8>> {
        self.inner.exec_pipe(command, args, stdin)
    }

    fn exec_command(
        &self,
        command: &str,
        args: &[&str],
        stdin: Option<&[u8]>,
    ) -> RuntimeResult<CommandOutput> {
        self.inner.exec_command(command, args, stdin)
    }

    fn exec_command_with_options(
        &self,
        command: &str,
        args: &[&str],
        stdin: Option<&[u8]>,
        options: &CommandOptions<'_>,
    ) -> RuntimeResult<CommandOutput> {
        self.inner
            .exec_command_with_options(command, args, stdin, options)
    }

    fn env_get(&self, name: &str) -> RuntimeResult<Option<String>> {
        self.inner.env_get(name)
    }

    fn env_all(&self) -> RuntimeResult<HashMap<String, String>> {
        self.inner.env_all()
    }

    fn runtime_metadata(&self) -> Option<serde_json::Value> {
        self.inner.runtime_metadata()
    }

    fn is_interactive(&self) -> bool {
        self.inner.is_interactive()
    }

    fn running_in_ci(&self) -> bool {
        self.inner.running_in_ci()
    }

    async fn fetch_url(&self, url: &str) -> RuntimeResult<(Vec<u8>, String)> {
        self.inner.fetch_url(url).await
    }

    async fn fetch_url_hardened(
        &self,
        url: &str,
        policy: &FetchPolicy,
    ) -> RuntimeResult<(Vec<u8>, String)> {
        self.inner.fetch_url_hardened(url, policy).await
    }

    fn can_rasterize_svg(&self) -> bool {
        self.inner.can_rasterize_svg()
    }

    async fn rasterize_svg(&self, svg: &[u8], max_side: u32) -> RuntimeResult<Vec<u8>> {
        self.inner.rasterize_svg(svg, max_side).await
    }

    fn os_name(&self) -> &'static str {
        self.inner.os_name()
    }

    fn arch(&self) -> &'static str {
        self.inner.arch()
    }

    fn cpu_time(&self) -> RuntimeResult<u64> {
        self.inner.cpu_time()
    }

    fn unix_timestamp(&self) -> RuntimeResult<u64> {
        self.inner.unix_timestamp()
    }

    fn local_utc_offset_seconds(&self, unix_timestamp: i64) -> i32 {
        self.inner.local_utc_offset_seconds(unix_timestamp)
    }

    fn monotonic_now_nanos(&self) -> u64 {
        self.inner.monotonic_now_nanos()
    }

    fn xdg_dir(&self, kind: XdgDirKind, subpath: Option<&Path>) -> RuntimeResult<PathBuf> {
        self.inner.xdg_dir(kind, subpath)
    }

    fn find_binary(&self, name: &str, env_var: &str) -> Option<PathBuf> {
        self.inner.find_binary(name, env_var)
    }

    fn print(&self, message: &str) {
        self.inner.print(message)
    }

    fn stdout_write(&self, data: &[u8]) -> RuntimeResult<()> {
        self.inner.stdout_write(data)
    }

    fn stderr_write(&self, data: &[u8]) -> RuntimeResult<()> {
        self.inner.stderr_write(data)
    }

    fn sass_available(&self) -> bool {
        self.inner.sass_available()
    }

    fn sass_compiler_name(&self) -> Option<&'static str> {
        self.inner.sass_compiler_name()
    }

    async fn compile_sass(
        &self,
        scss: &str,
        load_paths: &[PathBuf],
        minified: bool,
    ) -> RuntimeResult<SassOutput> {
        self.inner.compile_sass(scss, load_paths, minified).await
    }

    async fn cache_get(&self, namespace: &str, key: &str) -> RuntimeResult<Option<Vec<u8>>> {
        self.inner.cache_get(namespace, key).await
    }

    async fn cache_set(&self, namespace: &str, key: &str, value: &[u8]) -> RuntimeResult<()> {
        self.inner.cache_set(namespace, key, value).await
    }

    async fn cache_delete(&self, namespace: &str, key: &str) -> RuntimeResult<()> {
        self.inner.cache_delete(namespace, key).await
    }

    async fn cache_clear_namespace(&self, namespace: &str) -> RuntimeResult<()> {
        self.inner.cache_clear_namespace(namespace).await
    }

    async fn cache_list(&self, namespace: &str) -> RuntimeResult<Option<Vec<CacheEntryInfo>>> {
        self.inner.cache_list(namespace).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quarto_system_runtime::NativeRuntime;

    #[test]
    fn records_successful_reads_only() {
        let temp = tempfile::TempDir::new().unwrap();
        let (a, b) = (temp.path().join("a.txt"), temp.path().join("b.txt"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let recorder = ReadRecorder::new(Arc::new(NativeRuntime::new()));

        recorder.file_read(&a).unwrap();
        recorder.file_read(&a).unwrap();
        recorder.file_read_string(&b).unwrap();
        assert!(recorder.file_read(&temp.path().join("gone.txt")).is_err());
        assert!(recorder.path_exists(temp.path(), None).unwrap());

        assert_eq!(recorder.reads(), BTreeSet::from([a, b]));
    }
}
