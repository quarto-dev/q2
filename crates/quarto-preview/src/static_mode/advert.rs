//! A running static preview advertises itself at
//! `<project>/.quarto/preview/session.json` (bd-0eu69rf6, Q3 of plan
//! `claude-notes/plans/2026-12-15-resolve-preview-page.md`; the format
//! bd-43pywabl's attached mode is meant to reuse), so a tool that holds a
//! source file and no LSP connection can find the session serving it: walk
//! up from the file to the nearest `.quarto/preview/session.json`, check
//! that `pid` is alive and that `host:port` answers, then ask
//! [`super::PAGE_PATH`] for the page.
//!
//! The file is written atomically (a temporary file renamed over it) once
//! the server listens, and removed when the session stops cleanly, unless
//! another session has replaced it meanwhile. A session that is killed
//! leaves it behind; that is why readers check the pid.
//!
//! One file per project directory: a second session on the same root
//! replaces the first's advertisement, and the last one started wins. Two
//! lone documents in one directory share a project directory, so the same
//! holds for them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where the advertisement lives, relative to the project directory.
pub const ADVERT_REL: &str = ".quarto/preview/session.json";

/// The advertisement's format version. Readers ignore a version they do
/// not know.
pub const ADVERT_VERSION: u32 = 1;

/// The contents of `session.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionAdvert {
    pub version: u32,
    /// The process hosting the session (`q2 preview --static` or `q2 lsp`).
    pub pid: u32,
    pub host: String,
    pub port: u16,
    /// The session's start page.
    pub url: String,
    /// What the session renders: the project root, or the lone document.
    /// Forward slashes.
    pub root: String,
    /// `--to`, when the session was started with one.
    pub format: Option<String>,
    /// The page-lookup route ([`super::PAGE_PATH`]).
    pub page_lookup: String,
}

impl SessionAdvert {
    /// The advertisement file for `project_dir`.
    pub fn path(project_dir: &Path) -> PathBuf {
        project_dir.join(ADVERT_REL)
    }

    /// Write the advertisement for `project_dir`, replacing any other.
    pub fn write(&self, project_dir: &Path) -> std::io::Result<()> {
        let path = Self::path(project_dir);
        let dir = path.parent().expect("ADVERT_REL has a parent");
        std::fs::create_dir_all(dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        // Unique per session, so two sessions writing at once never share
        // a temporary file.
        let tmp = dir.join(format!("session.json.{}-{}.tmp", self.pid, self.port));
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    /// Remove the advertisement for `project_dir` if it is still this
    /// session's (same pid and port). Returns whether it removed it.
    pub fn remove_if_ours(&self, project_dir: &Path) -> std::io::Result<bool> {
        let path = Self::path(project_dir);
        let current = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        let ours = serde_json::from_slice::<SessionAdvert>(&current)
            .is_ok_and(|current| current.pid == self.pid && current.port == self.port);
        if !ours {
            return Ok(false);
        }
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advert(pid: u32, port: u16) -> SessionAdvert {
        SessionAdvert {
            version: ADVERT_VERSION,
            pid,
            host: "127.0.0.1".into(),
            port,
            url: format!("http://127.0.0.1:{port}/"),
            root: "/p".into(),
            format: None,
            page_lookup: super::super::PAGE_PATH.into(),
        }
    }

    #[test]
    fn write_puts_camel_case_json_under_dot_quarto_and_leaves_no_temp_file() {
        let temp = tempfile::TempDir::new().unwrap();
        advert(42, 8123).write(temp.path()).unwrap();

        let path = temp
            .path()
            .join(".quarto")
            .join("preview")
            .join("session.json");
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "version": 1, "pid": 42, "host": "127.0.0.1", "port": 8123,
                "url": "http://127.0.0.1:8123/", "root": "/p", "format": null,
                "pageLookup": "/__q2-preview/page",
            })
        );
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["session.json"]);
    }

    #[test]
    fn a_second_write_replaces_the_first() {
        let temp = tempfile::TempDir::new().unwrap();
        advert(1, 1000).write(temp.path()).unwrap();
        advert(2, 2000).write(temp.path()).unwrap();
        let current: SessionAdvert =
            serde_json::from_slice(&std::fs::read(SessionAdvert::path(temp.path())).unwrap())
                .unwrap();
        assert_eq!(current, advert(2, 2000));
    }

    #[test]
    fn remove_takes_away_only_its_own_advertisement() {
        let temp = tempfile::TempDir::new().unwrap();
        let first = advert(1, 1000);
        first.write(temp.path()).unwrap();
        let second = advert(1, 2000); // same process (q2 lsp), another session
        second.write(temp.path()).unwrap();

        assert!(!first.remove_if_ours(temp.path()).unwrap());
        assert!(SessionAdvert::path(temp.path()).exists());
        assert!(second.remove_if_ours(temp.path()).unwrap());
        assert!(!SessionAdvert::path(temp.path()).exists());
        // Nothing left to remove.
        assert!(!second.remove_if_ours(temp.path()).unwrap());
    }

    #[test]
    fn an_unreadable_advertisement_is_not_ours_and_stays() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = SessionAdvert::path(temp.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not json").unwrap();
        assert!(!advert(1, 1000).remove_if_ours(temp.path()).unwrap());
        assert!(path.exists());
    }
}
