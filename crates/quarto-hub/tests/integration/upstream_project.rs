//! A project-mode hub syncing a local directory with an upstream project
//! (`q2 hub --project <dir> --upstream … --upstream-index …`).
//!
//! These pin the first-attach rules (claude-notes/plans/
//! 2026-12-07-hub-sync-with-connect.md, "First attach"):
//!
//! | Local directory              | Upstream  | Result                    |
//! |------------------------------|-----------|---------------------------|
//! | empty                        | has files | clone                     |
//! | files, never attached        | has files | refuse unless they match  |
//! | files, attached to this one  | has files | resume (two-way sync)     |
//! | files, attached to another   | any       | refuse                    |
//! | files                        | empty     | push                      |
//!
//! and a live round trip in both directions.

use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use automerge::{ROOT, ReadDoc, transaction::Transactable};
use quarto_hub::context::{HubConfig, HubContext, SharedContext};
use quarto_hub::server::build_router_with_state;
use quarto_hub::storage::StorageManager;
use quarto_hub::upstream::{UpstreamConfig, UpstreamRecord};
use samod::{DocHandle, DocumentId, Repo};
use tempfile::TempDir;
use tokio::net::TcpListener;

const TIMEOUT: Duration = Duration::from_secs(15);

/// A project-mode upstream hub over `files`, served on a free port.
struct Upstream {
    ctx: SharedContext,
    url: String,
    _project: TempDir,
    _data: TempDir,
}

impl Upstream {
    async fn start(files: &[(&str, &str)]) -> Self {
        let project = TempDir::new().unwrap();
        write_files(project.path(), files);
        let data = TempDir::new().unwrap();
        let storage = StorageManager::new_with_data_dir(project.path(), data.path()).unwrap();
        let ctx: SharedContext = Arc::new(HubContext::new(storage, quiet_config()).await.unwrap());
        let router = build_router_with_state(ctx.clone()).await.unwrap();
        let router = router.with_state(ctx.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        Self {
            ctx,
            url: format!("ws://{addr}/ws"),
            _project: project,
            _data: data,
        }
    }

    fn config(&self) -> UpstreamConfig {
        UpstreamConfig {
            url: self.url.clone(),
            index_doc_id: self.ctx.index().document_id(),
            token_source: None,
            record: UpstreamRecord {
                connect_content_guid: Some("0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f0".to_string()),
                ..UpstreamRecord::default()
            },
        }
    }

    /// The upstream's current text for `path`, if it has the file.
    async fn text(&self, path: &str) -> Option<String> {
        let id = self.ctx.index().get_file(path)?;
        find(self.ctx.repo(), &id).await.and_then(|h| text_of(&h))
    }
}

fn quiet_config() -> HubConfig {
    HubConfig {
        port: 0,
        sync_interval_secs: None,
        watch_enabled: false,
        register_root_ws: false,
        ..HubConfig::default()
    }
}

fn write_files(root: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// A project-mode hub over `project` syncing with `upstream`. Its hub data
/// lives in `data`, so a test can stop it and start it again.
async fn start_local(
    project: &Path,
    data: &Path,
    upstream: UpstreamConfig,
) -> quarto_hub::error::Result<HubContext> {
    let storage = StorageManager::new_with_data_dir(project, data).unwrap();
    let config = HubConfig {
        upstream: Some(upstream),
        ..quiet_config()
    };
    HubContext::new(storage, config).await
}

fn text_of(handle: &DocHandle) -> Option<String> {
    handle.with_document(|doc| {
        let (_, obj) = doc.get(ROOT, "text").ok().flatten()?;
        doc.text(&obj).ok()
    })
}

async fn find(repo: &Repo, doc_id: &str) -> Option<DocHandle> {
    let bare = doc_id.strip_prefix("automerge:").unwrap_or(doc_id);
    repo.find(DocumentId::from_str(bare).unwrap())
        .await
        .unwrap()
}

fn set_text(handle: &DocHandle, text: &str) {
    handle.with_document(|doc| {
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            let (_, obj) = tx.get(ROOT, "text")?.unwrap();
            tx.update_text(&obj, text)?;
            Ok(())
        })
        .unwrap();
    });
}

/// Poll `check` until it returns `Some`, or panic after [`TIMEOUT`].
async fn eventually<T, F, Fut>(what: &str, mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    loop {
        if let Some(v) = check().await {
            return v;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn read(root: &Path, path: &str) -> Option<String> {
    std::fs::read_to_string(root.join(path)).ok()
}

#[tokio::test]
async fn an_empty_directory_clones_the_upstream_project() {
    let upstream = Upstream::start(&[("a.qmd", "alpha\n"), ("sub/b.qmd", "beta\n")]).await;
    let local = TempDir::new().unwrap();
    let data = TempDir::new().unwrap();

    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("cloning into an empty directory");

    assert_eq!(read(local.path(), "a.qmd").as_deref(), Some("alpha\n"));
    assert_eq!(read(local.path(), "sub/b.qmd").as_deref(), Some("beta\n"));

    // The attachment is recorded, with the record the caller gave.
    let stored = ctx.storage().upstream().expect("upstream recorded");
    assert_eq!(stored.url, upstream.url);
    assert_eq!(stored.index_document_id, upstream.ctx.index().document_id());
    assert_eq!(stored.record, upstream.config().record);
}

#[tokio::test]
async fn an_unattached_directory_with_differing_files_is_refused() {
    let upstream = Upstream::start(&[("a.qmd", "upstream text\n")]).await;
    let local = TempDir::new().unwrap();
    write_files(local.path(), &[("a.qmd", "local text\n")]);
    let data = TempDir::new().unwrap();

    let err = start_local(local.path(), data.path(), upstream.config())
        .await
        .err()
        .expect("differing files must refuse the attach");
    let msg = err.to_string();
    assert!(msg.contains("a.qmd"), "{msg}");

    // Neither side changed.
    assert_eq!(read(local.path(), "a.qmd").as_deref(), Some("local text\n"));
    assert_eq!(
        upstream.text("a.qmd").await.as_deref(),
        Some("upstream text\n")
    );
    // Nothing recorded, so the next attempt is checked again.
    let storage = StorageManager::new_with_data_dir(local.path(), data.path()).unwrap();
    assert!(storage.upstream().is_none());
}

#[tokio::test]
async fn an_unattached_directory_with_extra_files_is_refused() {
    let upstream = Upstream::start(&[("a.qmd", "same\n")]).await;
    let local = TempDir::new().unwrap();
    write_files(
        local.path(),
        &[("a.qmd", "same\n"), ("extra.qmd", "mine\n")],
    );
    let data = TempDir::new().unwrap();

    let err = start_local(local.path(), data.path(), upstream.config())
        .await
        .err()
        .expect("a local file the upstream lacks must refuse the attach");
    let msg = err.to_string();
    assert!(msg.contains("extra.qmd"), "{msg}");
    assert!(!upstream.ctx.index().has_file("extra.qmd"));
}

#[tokio::test]
async fn an_unattached_directory_whose_files_match_attaches() {
    let upstream = Upstream::start(&[("a.qmd", "same\n"), ("b.qmd", "only upstream\n")]).await;
    let local = TempDir::new().unwrap();
    write_files(local.path(), &[("a.qmd", "same\n")]);
    let data = TempDir::new().unwrap();

    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("matching files attach");
    assert!(ctx.storage().upstream().is_some());
    assert_eq!(read(local.path(), "a.qmd").as_deref(), Some("same\n"));
    assert_eq!(
        read(local.path(), "b.qmd").as_deref(),
        Some("only upstream\n")
    );
}

#[tokio::test]
async fn local_files_are_pushed_into_an_empty_upstream_project() {
    let upstream = Upstream::start(&[]).await;
    let local = TempDir::new().unwrap();
    write_files(local.path(), &[("a.qmd", "from disk\n")]);
    let data = TempDir::new().unwrap();

    let _ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("pushing into an empty project");

    let text = eventually("a.qmd on the upstream", || async {
        upstream.text("a.qmd").await
    })
    .await;
    assert_eq!(text, "from disk\n");
}

/// A symlink in the directory is not a project file: its target may live
/// anywhere, and its content must never reach the upstream.
#[cfg(unix)]
#[tokio::test]
async fn symlinked_files_are_not_uploaded() {
    let secret = TempDir::new().unwrap();
    std::fs::write(secret.path().join("id_rsa"), "PRIVATE KEY").unwrap();

    let upstream = Upstream::start(&[]).await;
    let local = TempDir::new().unwrap();
    write_files(local.path(), &[("real.qmd", "real\n")]);
    std::os::unix::fs::symlink(
        secret.path().join("id_rsa"),
        local.path().join("secret.png"),
    )
    .unwrap();
    let data = TempDir::new().unwrap();

    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("pushing into an empty project");
    assert!(
        !ctx.index().has_file("secret.png"),
        "a symlink must never enter the index"
    );

    eventually("real.qmd on the upstream", || async {
        upstream.text("real.qmd").await
    })
    .await;
    assert!(!upstream.ctx.index().has_file("secret.png"));
}

/// Neither does a symlink keep a matching directory from attaching.
#[cfg(unix)]
#[tokio::test]
async fn symlinks_do_not_block_attaching() {
    let secret = TempDir::new().unwrap();
    std::fs::write(secret.path().join("id_rsa"), "PRIVATE KEY").unwrap();

    let upstream = Upstream::start(&[("a.qmd", "alpha\n")]).await;
    let local = TempDir::new().unwrap();
    write_files(local.path(), &[("a.qmd", "alpha\n")]);
    std::os::unix::fs::symlink(
        secret.path().join("id_rsa"),
        local.path().join("secret.png"),
    )
    .unwrap();
    let data = TempDir::new().unwrap();

    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("a symlink beside matching files must not block attaching");
    assert!(!ctx.index().has_file("secret.png"));
}

#[tokio::test]
async fn a_directory_attached_to_another_project_is_refused() {
    let first = Upstream::start(&[("a.qmd", "one\n")]).await;
    let second = Upstream::start(&[("a.qmd", "two\n")]).await;
    let local = TempDir::new().unwrap();
    let data = TempDir::new().unwrap();

    let ctx = start_local(local.path(), data.path(), first.config())
        .await
        .unwrap();
    ctx.shutdown().await;
    drop(ctx);

    let err = start_local(local.path(), data.path(), second.config())
        .await
        .err()
        .expect("a different project must be refused");
    let msg = err.to_string();
    assert!(msg.contains("different"), "{msg}");
    assert_eq!(read(local.path(), "a.qmd").as_deref(), Some("one\n"));
}

#[tokio::test]
async fn a_restart_resumes_and_merges_changes_from_both_sides() {
    let upstream = Upstream::start(&[("a.qmd", "line one\nline two\n")]).await;
    let local = TempDir::new().unwrap();
    let data = TempDir::new().unwrap();

    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .unwrap();
    ctx.shutdown().await;
    drop(ctx);

    // While the local hub is stopped: an edit on each side, and a new
    // local file.
    write_files(
        local.path(),
        &[
            ("a.qmd", "line one, edited locally\nline two\n"),
            ("new.qmd", "made offline\n"),
        ],
    );
    let a_id = upstream.ctx.index().get_file("a.qmd").unwrap();
    let up_a = find(upstream.ctx.repo(), &a_id).await.unwrap();
    set_text(&up_a, "line one\nline two, edited upstream\n");

    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("resuming the same project");
    // Startup merges what it has; the upstream edit may still be arriving.
    let merged = "line one, edited locally\nline two, edited upstream\n";
    let on_disk = eventually("the merged a.qmd on disk", || async {
        ctx.sync_all().await;
        read(local.path(), "a.qmd").filter(|t| t == merged)
    })
    .await;
    assert_eq!(on_disk, merged);
    let up_text = eventually("the merged a.qmd upstream", || async {
        upstream.text("a.qmd").await.filter(|t| t == merged)
    })
    .await;
    assert_eq!(up_text, merged);
    let new_text = eventually("new.qmd upstream", || async {
        upstream.text("new.qmd").await
    })
    .await;
    assert_eq!(new_text, "made offline\n");
}

#[tokio::test]
async fn edits_flow_both_ways_while_running() {
    let upstream = Upstream::start(&[("a.qmd", "start\n")]).await;
    let local = TempDir::new().unwrap();
    let data = TempDir::new().unwrap();
    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .unwrap();

    // Disk → upstream: edit a file and create one, then sync as the
    // watcher would.
    write_files(
        local.path(),
        &[("a.qmd", "edited on disk\n"), ("b.qmd", "new on disk\n")],
    );
    ctx.sync_file(&local.path().join("a.qmd")).await.unwrap();
    ctx.sync_file(&local.path().join("b.qmd")).await.unwrap();
    let a = eventually("the disk edit upstream", || async {
        upstream
            .text("a.qmd")
            .await
            .filter(|t| t == "edited on disk\n")
    })
    .await;
    assert_eq!(a, "edited on disk\n");
    let b = eventually("the new file upstream", || async {
        upstream.text("b.qmd").await
    })
    .await;
    assert_eq!(b, "new on disk\n");

    // Upstream → disk: an edit, and a file created upstream the way the
    // browser editor creates one (a new document plus an index entry).
    let a_id = upstream.ctx.index().get_file("a.qmd").unwrap();
    let up_a = find(upstream.ctx.repo(), &a_id).await.unwrap();
    set_text(&up_a, "edited upstream\n");
    let mut doc = automerge::Automerge::new();
    doc.transact::<_, _, automerge::AutomergeError>(|tx| {
        let obj = tx.put_object(ROOT, "text", automerge::ObjType::Text)?;
        tx.splice_text(&obj, 0, 0, "new upstream\n")?;
        Ok(())
    })
    .unwrap();
    let c = upstream.ctx.repo().create(doc).await.unwrap();
    upstream
        .ctx
        .index()
        .add_file("c.qmd", &c.document_id().to_string())
        .unwrap();

    let a_disk = eventually("the upstream edit on disk", || async {
        ctx.sync_all().await;
        read(local.path(), "a.qmd").filter(|t| t == "edited upstream\n")
    })
    .await;
    assert_eq!(a_disk, "edited upstream\n");
    let c_disk = eventually("the upstream file on disk", || async {
        ctx.sync_all().await;
        read(local.path(), "c.qmd")
    })
    .await;
    assert_eq!(c_disk, "new upstream\n");
}

/// The watcher reports sources only, so the periodic sync picks up other
/// new project files, such as images.
#[tokio::test]
async fn the_periodic_sync_adds_new_binary_files() {
    let upstream = Upstream::start(&[("a.qmd", "x\n")]).await;
    let local = TempDir::new().unwrap();
    let data = TempDir::new().unwrap();
    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .unwrap();

    let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
    std::fs::write(local.path().join("plot.png"), png).unwrap();
    // Not a project file: never uploaded.
    std::fs::write(local.path().join("notes.txt"), "private\n").unwrap();
    ctx.sync_all().await;

    let listed = eventually("plot.png in the upstream index", || async {
        upstream.ctx.index().get_file("plot.png")
    })
    .await;
    assert!(!listed.is_empty());
    assert!(!upstream.ctx.index().has_file("notes.txt"));
}

// ── What an upstream collaborator can reach on the local disk ───────────
//
// The upstream index is written by everyone who may sync the project, so
// its keys are untrusted: only project files may be read or written.

/// A text document on the upstream at index key `path`, as a
/// collaborator's client would add one.
async fn collaborator_adds(upstream: &Upstream, path: &str, text: &str) -> DocHandle {
    let mut doc = automerge::Automerge::new();
    doc.transact::<_, _, automerge::AutomergeError>(|tx| {
        let obj = tx.put_object(ROOT, "text", automerge::ObjType::Text)?;
        tx.update_text(&obj, text)?;
        Ok(())
    })
    .unwrap();
    let handle = upstream.ctx.repo().create(doc).await.unwrap();
    upstream
        .ctx
        .index()
        .add_file(path, &handle.document_id().to_string())
        .unwrap();
    handle
}

#[tokio::test]
async fn an_upstream_entry_for_a_non_project_file_is_neither_read_nor_written() {
    let upstream = Upstream::start(&[("a.qmd", "alpha\n")]).await;
    let bait = collaborator_adds(&upstream, ".env", "x").await;
    let bait_id = bait.document_id().to_string();

    let local = TempDir::new().unwrap();
    write_files(
        local.path(),
        &[("a.qmd", "alpha\n"), (".env", "SECRET=hunter2\n")],
    );
    let data = TempDir::new().unwrap();
    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("the project files match");

    // Not read: the initial sync left the local copy of the document alone.
    let local_copy = eventually("the bait document locally", || async {
        find(ctx.repo(), &bait_id).await
    })
    .await;
    assert_eq!(text_of(&local_copy).as_deref(), Some("x"));

    // Not written: the collaborator's edit arrives, and the file stays.
    set_text(&bait, "OVERWRITTEN\n");
    eventually("the collaborator's edit locally", || async {
        text_of(&local_copy).filter(|t| t == "OVERWRITTEN\n")
    })
    .await;
    let result = ctx.sync_all().await;
    assert_eq!(result.unsupported, vec![".env".to_string()]);
    assert_eq!(
        read(local.path(), ".env").as_deref(),
        Some("SECRET=hunter2\n")
    );
    assert_eq!(text_of(&local_copy).as_deref(), Some("OVERWRITTEN\n"));
}

#[tokio::test]
async fn upstream_entries_that_are_not_project_files_are_not_created() {
    let upstream = Upstream::start(&[("a.qmd", "alpha\n")]).await;
    let planted = [
        ".Rprofile",
        ".git/hooks/pre-commit",
        ".quarto/hub/planted.json",
        "node_modules/x.qmd",
        "notes.txt",
    ];
    for path in planted {
        collaborator_adds(&upstream, path, "planted\n").await;
    }
    let local = TempDir::new().unwrap();
    let data = TempDir::new().unwrap();
    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("cloning");

    assert_eq!(read(local.path(), "a.qmd").as_deref(), Some("alpha\n"));
    for path in planted {
        assert!(
            !local.path().join(path).exists(),
            "{path} must not be created"
        );
    }
    let mut unsupported = ctx.sync_all().await.unsupported;
    unsupported.sort();
    assert_eq!(unsupported, planted.map(String::from).to_vec());
}

/// The watcher path applies the same rule as the periodic sync.
#[tokio::test]
async fn a_watched_change_to_a_non_project_file_is_not_synced() {
    let upstream = Upstream::start(&[("a.qmd", "alpha\n")]).await;
    let bait = collaborator_adds(&upstream, ".env", "x").await;
    let bait_id = bait.document_id().to_string();
    let local = TempDir::new().unwrap();
    write_files(local.path(), &[("a.qmd", "alpha\n"), (".env", "ONE\n")]);
    let data = TempDir::new().unwrap();
    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("the project files match");
    let local_copy = eventually("the bait document locally", || async {
        find(ctx.repo(), &bait_id).await
    })
    .await;

    let root = ctx.storage().project_root().unwrap().to_path_buf();
    std::fs::write(root.join(".env"), "TWO\n").unwrap();
    let synced = ctx.sync_file(&root.join(".env")).await.unwrap();
    assert!(synced.is_none(), "got {synced:?}");
    assert_eq!(text_of(&local_copy).as_deref(), Some("x"));
}

// ── Symlinks: synced only when they resolve inside the project ─────────

/// A link to another project file is compared like any file, so one that
/// differs from the upstream copy keeps the directory from attaching.
#[cfg(unix)]
#[tokio::test]
async fn a_symlink_inside_the_project_that_differs_is_refused() {
    let upstream = Upstream::start(&[("a.qmd", "UPSTREAM TEXT\n"), ("b.qmd", "beta\n")]).await;
    let local = TempDir::new().unwrap();
    write_files(local.path(), &[("b.qmd", "beta\n")]);
    std::os::unix::fs::symlink(local.path().join("b.qmd"), local.path().join("a.qmd")).unwrap();
    let data = TempDir::new().unwrap();

    let err = start_local(local.path(), data.path(), upstream.config())
        .await
        .err()
        .expect("a.qmd differs from the upstream copy");
    assert!(err.to_string().contains("a.qmd"), "{err}");
    assert_eq!(
        upstream.text("a.qmd").await.as_deref(),
        Some("UPSTREAM TEXT\n")
    );
}

/// A new file reached through a symlinked directory lives outside the
/// project, and is not added.
#[cfg(unix)]
#[tokio::test]
async fn a_new_file_under_a_symlinked_directory_is_not_added() {
    let outside = TempDir::new().unwrap();
    std::fs::write(outside.path().join("notes.qmd"), "OUTSIDE\n").unwrap();
    let upstream = Upstream::start(&[]).await;
    let local = TempDir::new().unwrap();
    write_files(local.path(), &[("real.qmd", "real\n")]);
    std::os::unix::fs::symlink(outside.path(), local.path().join("linked")).unwrap();
    let data = TempDir::new().unwrap();
    let ctx = start_local(local.path(), data.path(), upstream.config())
        .await
        .expect("pushing into an empty project");

    let root = ctx.storage().project_root().unwrap().to_path_buf();
    let synced = ctx.sync_file(&root.join("linked/notes.qmd")).await.unwrap();
    assert!(synced.is_none(), "got {synced:?}");
    assert!(!ctx.index().has_file("linked/notes.qmd"));
}
