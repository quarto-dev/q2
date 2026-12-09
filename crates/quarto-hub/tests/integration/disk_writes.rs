//! Edits from peers reach the project directory promptly, without the
//! periodic sync (`quarto_hub::disk_writer`).

use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use automerge::{Automerge, ObjType, ROOT, ReadDoc, transaction::Transactable};
use quarto_hub::context::{HubConfig, HubContext, SharedContext};
use quarto_hub::disk_writer::run_disk_writer;
use quarto_hub::index::IndexDocument;
use quarto_hub::server::build_router_with_state;
use quarto_hub::storage::StorageManager;
use samod::{DocHandle, DocumentId, Repo};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::sync::watch;

/// Far below the periodic sync's 30 s, which is off here anyway.
const PROMPT: Duration = Duration::from_secs(5);

struct Hub {
    ctx: SharedContext,
    url: String,
    project: TempDir,
    _data: TempDir,
    _stop: watch::Sender<bool>,
}

/// A project-mode hub over `files`, served on a free port, with the
/// periodic sync and the file watcher off and the disk writer running.
async fn start_hub(files: &[(&str, &str)]) -> Hub {
    let project = TempDir::new().unwrap();
    for (name, text) in files {
        std::fs::write(project.path().join(name), text).unwrap();
    }
    let data = TempDir::new().unwrap();
    let storage = StorageManager::new_with_data_dir(project.path(), data.path()).unwrap();
    let config = HubConfig {
        port: 0,
        sync_interval_secs: None,
        watch_enabled: false,
        register_root_ws: false,
        ..HubConfig::default()
    };
    let ctx: SharedContext = Arc::new(HubContext::new(storage, config).await.unwrap());
    let router = build_router_with_state(ctx.clone()).await.unwrap();
    let router = router.with_state(ctx.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let (stop, stop_rx) = watch::channel(false);
    tokio::spawn(run_disk_writer(ctx.clone(), stop_rx));
    Hub {
        ctx,
        url: format!("ws://{addr}/ws"),
        project,
        _data: data,
        _stop: stop,
    }
}

/// A browser stand-in connected to `url`.
async fn client(url: &str) -> Repo {
    let repo = Repo::build_tokio().load().await;
    repo.dial_websocket(url.parse().unwrap(), samod::BackoffConfig::default())
        .unwrap()
        .established()
        .await
        .unwrap();
    repo
}

fn text_of(handle: &DocHandle) -> Option<String> {
    handle.with_document(|doc| {
        let (_, obj) = doc.get(ROOT, "text").ok().flatten()?;
        doc.text(&obj).ok()
    })
}

async fn find_text_doc(repo: &Repo, doc_id: &str) -> DocHandle {
    let bare = doc_id.strip_prefix("automerge:").unwrap_or(doc_id);
    let id = DocumentId::from_str(bare).unwrap();
    let deadline = tokio::time::Instant::now() + PROMPT;
    loop {
        if let Ok(Some(h)) = repo.find(id.clone()).await
            && text_of(&h).is_some()
        {
            return h;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{doc_id} never arrived"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn append(handle: &DocHandle, suffix: &str) {
    handle.with_document(|doc| {
        doc.transact::<_, _, automerge::AutomergeError>(|tx| {
            let (_, obj) = tx.get(ROOT, "text")?.unwrap();
            let len = tx.length(&obj);
            tx.splice_text(&obj, len, 0, suffix)?;
            Ok(())
        })
        .unwrap();
    });
}

/// Wait up to [`PROMPT`] for `path` to read `want`.
async fn file_becomes(path: &Path, want: &str) {
    let deadline = tokio::time::Instant::now() + PROMPT;
    loop {
        let got = std::fs::read_to_string(path).ok();
        if got.as_deref() == Some(want) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{} is {got:?}, expected {want:?}",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn a_peer_edit_reaches_disk_promptly() {
    let hub = start_hub(&[("a.qmd", "base\n")]).await;
    let a_id = hub.ctx.index().get_file("a.qmd").unwrap();
    let client = client(&hub.url).await;
    let a = find_text_doc(&client, &a_id).await;

    append(&a, "typed in the browser\n");
    file_becomes(
        &hub.project.path().join("a.qmd"),
        "base\ntyped in the browser\n",
    )
    .await;

    // And again: the writer keeps listening after its first write.
    append(&a, "more\n");
    file_becomes(
        &hub.project.path().join("a.qmd"),
        "base\ntyped in the browser\nmore\n",
    )
    .await;
}

#[tokio::test]
async fn a_file_a_peer_adds_is_created_and_then_kept_current() {
    let hub = start_hub(&[("a.qmd", "base\n")]).await;
    let client = client(&hub.url).await;
    let index = IndexDocument::load(&client, &hub.ctx.index().document_id())
        .await
        .unwrap()
        .expect("the index reaches the client");

    let mut doc = Automerge::new();
    doc.transact::<_, _, automerge::AutomergeError>(|tx| {
        let obj = tx.put_object(ROOT, "text", ObjType::Text)?;
        tx.splice_text(&obj, 0, 0, "new\n")?;
        Ok(())
    })
    .unwrap();
    let new = client.create(doc).await.unwrap();
    index
        .add_file("new.qmd", &new.document_id().to_string())
        .unwrap();

    let path = hub.project.path().join("new.qmd");
    file_becomes(&path, "new\n").await;

    append(&new, "edited\n");
    file_becomes(&path, "new\nedited\n").await;
}
