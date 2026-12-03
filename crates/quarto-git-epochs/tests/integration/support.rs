//! Shared helpers: fixture paths and temporary repositories.

use quarto_git_epochs::arrival::normalize_text;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `ts-packages/quarto-git-epochs/fixtures`, shared with the TypeScript package.
pub fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ts-packages/quarto-git-epochs/fixtures")
}

pub fn read_fixture_json(rel: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(fixtures_dir().join(rel)).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Runs git in `dir`; panics with stderr on failure. Returns trimmed stdout.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub fn init_repo(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.email", "t@example.com"]);
    git(dir, &["config", "user.name", "T"]);
    git(dir, &["config", "core.autocrlf", "false"]);
}

pub fn put(dir: &Path, rel: &str, content: &[u8]) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

pub fn commit_all(dir: &Path, msg: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", msg]);
    git(dir, &["rev-parse", "HEAD"])
}

/// Rewrites a Windows verbatim path to its plain spelling: `\\?\C:\x` to `C:\x`, `\\?\UNC\h\s` to
/// `\\h\s`. Any other path is returned unchanged, on every OS. Git for Windows rejects a verbatim path as a
/// worktree or clone destination ("could not create leading directories ... Invalid argument"), and
/// `std::fs::canonicalize` returns one.
pub fn strip_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// A canonicalized temp directory (macOS `/var` is a symlink to `/private/var`), in its plain spelling.
pub fn temp_dir() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let p = strip_verbatim(&t.path().canonicalize().unwrap());
    (t, p)
}

#[cfg(test)]
mod tests {
    use super::strip_verbatim;
    use std::path::Path;

    #[test]
    fn a_verbatim_drive_path_becomes_plain() {
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\C:\Users\x\repo")),
            Path::new(r"C:\Users\x\repo")
        );
    }

    #[test]
    fn a_verbatim_unc_path_becomes_a_plain_share_path() {
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\UNC\host\share\repo")),
            Path::new(r"\\host\share\repo")
        );
    }

    #[test]
    fn other_paths_are_unchanged() {
        for p in [r"C:\plain", "/var/x", r"\\?\Volume{1234}\x", "rel/p"] {
            assert_eq!(strip_verbatim(Path::new(p)), Path::new(p), "{p}");
        }
    }
}

/// Commits `rel` with LF content, then re-checks it out under `core.autocrlf=true`, so the working copy holds
/// CRLF the way a Windows checkout does. Returns the disk bytes (asserted to contain CRLF for text).
pub fn crlf_checkout(dir: &Path, rel: &str, blob: &[u8]) -> Vec<u8> {
    init_repo(dir);
    put(dir, rel, blob);
    commit_all(dir, "base");
    git(dir, &["config", "core.autocrlf", "true"]);
    std::fs::remove_file(dir.join(rel)).unwrap();
    git(dir, &["checkout", "--", rel]);
    std::fs::read(dir.join(rel)).unwrap()
}

/// Text compares after CRLF normalization; a file with a NUL byte is binary and compares by its bytes.
pub fn content_key(bytes: &[u8]) -> String {
    let head = &bytes[..bytes.len().min(8000)];
    if head.contains(&0) {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        return format!("bytes:{hex}");
    }
    normalize_text(&String::from_utf8_lossy(bytes))
}

/// The comparison key of a working-tree file; empty when the file is absent.
pub fn read_key(dir: &Path, rel: &str) -> String {
    std::fs::read(dir.join(rel))
        .map(|b| content_key(&b))
        .unwrap_or_default()
}

/// Applies a `write`, `writeBinary` or `remove` scenario step. A write counts as synced at once, as the simulated
/// peer treats it as the author's editor edit. Returns false for a git step, which the caller runs.
pub fn apply_file_step(
    dir: &Path,
    step: &serde_json::Value,
    synced: &mut HashMap<String, String, impl std::hash::BuildHasher>,
) -> bool {
    if let Some(w) = step.get("write") {
        let (p, c) = (w["path"].as_str().unwrap(), w["content"].as_str().unwrap());
        put(dir, p, c.as_bytes());
        synced.insert(p.to_string(), content_key(c.as_bytes()));
        return true;
    }
    if let Some(w) = step.get("writeBinary") {
        let p = w["path"].as_str().unwrap();
        let hex = w["hex"].as_str().unwrap();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        put(dir, p, &bytes);
        synced.insert(p.to_string(), content_key(&bytes));
        return true;
    }
    if let Some(r) = step.get("remove") {
        let p = r.as_str().unwrap();
        std::fs::remove_file(dir.join(p)).unwrap();
        synced.remove(p);
        return true;
    }
    false
}

/// Runs a scenario's `git` step in `dir` and checks its exit status against `expectFail`.
pub fn run_git_step(dir: &Path, id: &str, label: &str, step: &serde_json::Value) {
    let args: Vec<&str> = step["git"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    let res = Command::new("git")
        .args(&args)
        .current_dir(dir)
        .output()
        .unwrap();
    if step["expectFail"].as_bool().unwrap_or(false) {
        assert!(!res.status.success(), "{label} was expected to fail");
    } else {
        assert!(
            res.status.success(),
            "{id}: git {args:?}: {}",
            String::from_utf8_lossy(&res.stderr)
        );
    }
}
