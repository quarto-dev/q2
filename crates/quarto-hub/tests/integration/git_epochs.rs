//! Hub integration of git epochs (GE-3): the gate, the registry, arrival, flips, unlist and relist.
//!
//! Every test builds a real temporary git repository, a real `HubContext`, and real Automerge docs. The
//! controller's clock is explicit (`git_tick_at`), so no test sleeps for the quiet window.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use automerge::{Automerge, ROOT, transaction::Transactable};
use quarto_git_epochs::registry::doc as regdoc;
use quarto_git_epochs::registry::{self, RegistryOp};
use quarto_hub::git_epochs::{GitTracking, blob_id, now_ms};
use quarto_hub::index::{CaptureRef, CaptureState};
use quarto_hub::sync::{DiskWritePolicy, SyncResult};
use tempfile::TempDir;

use super::support::{Rig, git, unreachable_doc_id};

// ---------------------------------------------------------------- harness

const A: &str = "# A\n\nmain text\n";
const B: &str = "# B\n\nmain b\n";

async fn two_files(policy: DiskWritePolicy) -> Rig {
    Rig::new(policy, &[("a.qmd", A.as_bytes()), ("b.qmd", B.as_bytes())]).await
}

/// `a.qmd` differs on branch `other`.
fn make_other_branch(rig: &Rig, a: &str) {
    rig.git(&["switch", "-q", "-c", "other"]);
    rig.write("a.qmd", a);
    rig.git(&["commit", "-qam", "other a"]);
    rig.git(&["switch", "-q", "main"]);
}

const BOTH: [DiskWritePolicy; 2] = [DiskWritePolicy::WriteBack, DiskWritePolicy::ReadOnly];

// ---------------------------------------------------------------- gate

#[tokio::test]
async fn a_marker_stops_every_entry_point_and_removal_resumes_them() {
    for policy in BOTH {
        let rig = two_files(policy).await;
        let id = rig.doc_id("a.qmd");
        let lock = rig.dir.join(".git/index.lock");
        std::fs::write(&lock, "").unwrap();

        // A guest edit reaches the doc; the periodic sync must not write it.
        rig.edit_doc(&id, "# A\n\nguest edit\n").await;
        let all = rig.ctx.sync_all().await;
        assert_eq!(all.skipped, 2, "{policy:?}: the full sync skips everything");
        assert_eq!(rig.read("a.qmd"), A);

        // The watcher path syncs nothing either.
        let one = rig.ctx.sync_file(&rig.dir.join("a.qmd")).await.unwrap();
        assert_eq!(one, Some(SyncResult::Skipped));
        assert_eq!(rig.read("a.qmd"), A);

        // A disk edit does not merge into the doc.
        rig.write("b.qmd", "# B\n\nedited on disk\n");
        rig.ctx.sync_all().await;
        assert_eq!(rig.text("b.qmd").await, B);

        std::fs::remove_file(&lock).unwrap();
        rig.settle().await;
        // The periodic pass leaves a file written in the last 500 ms for the next tick (G1).
        tokio::time::sleep(Duration::from_millis(700)).await;
        rig.ctx.sync_all().await;
        assert_eq!(rig.text("b.qmd").await, "# B\n\nedited on disk\n");
        if policy == DiskWritePolicy::WriteBack {
            assert_eq!(rig.read("a.qmd"), "# A\n\nguest edit\n");
        }
    }
}

#[tokio::test]
async fn the_initial_sync_and_reconcile_wait_for_an_open_gate() {
    let project = TempDir::new().unwrap();
    let dir = project.path().canonicalize().unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["config", "user.email", "t@example.com"]);
    git(&dir, &["config", "user.name", "T"]);
    std::fs::write(dir.join("a.qmd"), A).unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "init"]);
    std::fs::write(dir.join(".git/index.lock"), "").unwrap();

    let data = TempDir::new().unwrap();
    let ctx = Rig::start(
        &dir,
        data.path(),
        DiskWritePolicy::WriteBack,
        GitTracking::Track,
    )
    .await;
    assert!(
        ctx.index().get_all_files().is_empty(),
        "reconcile is skipped while a marker is set"
    );

    std::fs::remove_file(dir.join(".git/index.lock")).unwrap();
    let t = now_ms();
    ctx.git_tick_at(t).await;
    ctx.git_tick_at(t + 1_100).await;
    assert!(
        ctx.index().has_file("a.qmd"),
        "startup ran on the first open tick"
    );
    assert!(ctx.git_epochs().unwrap().sidecar_doc().is_some());
}

#[tokio::test]
async fn a_marker_that_appears_after_the_read_wins() {
    for policy in BOTH {
        let rig = two_files(policy).await;
        let lock = rig.dir.join(".git/index.lock");
        let l = lock.clone();
        *rig.ctx
            .git_epochs()
            .unwrap()
            .hooks
            .after_read
            .lock()
            .unwrap() = Some(Box::new(move |_| {
            std::fs::write(&l, "").unwrap();
        }));
        rig.write("a.qmd", "# A\n\ndisk edit\n");
        let r = rig.ctx.sync_file(&rig.dir.join("a.qmd")).await.unwrap();
        assert_eq!(r, Some(SyncResult::Skipped), "{policy:?}");
        assert_eq!(rig.text("a.qmd").await, A, "nothing merged");
        assert_eq!(rig.read("a.qmd"), "# A\n\ndisk edit\n", "nothing written");
    }
}

#[tokio::test]
async fn a_reflog_change_alone_makes_the_gate_pending_before_any_tick() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    assert!(!rig.ctx.git_status().pending);
    let reflog = rig.dir.join(".git/logs/HEAD");
    let mut text = std::fs::read_to_string(&reflog).unwrap();
    text.push_str("0000000000000000000000000000000000000000 0000000000000000000000000000000000000000 T <t@example.com> 1 +0000\treset: moving to HEAD\n");
    std::fs::write(&reflog, text).unwrap();
    let all = rig.ctx.sync_all().await;
    assert_eq!(all.skipped, 2, "the entry point holds its files first");
    assert!(rig.ctx.git_status().pending);
}

// ---------------------------------------------------------------- commit, checkout

#[tokio::test]
async fn a_commit_moves_the_registry_forward_and_changes_no_index_entry() {
    for policy in BOTH {
        let rig = two_files(policy).await;
        let id = rig.doc_id("a.qmd");
        let old_blob = rig.blob_of("HEAD", "a.qmd");
        assert_eq!(rig.entry_for("a.qmd", &old_blob).len(), 1);
        let before_heads = rig.index_heads();

        rig.write("a.qmd", "# A\n\nedited\n");
        rig.ctx.sync_all().await;
        rig.git(&["commit", "-qam", "edit a"]);
        rig.settle().await;

        let new_blob = rig.blob_of("HEAD", "a.qmd");
        let moved = rig.entry_for("a.qmd", &new_blob);
        assert_eq!(moved.len(), 1, "{policy:?}");
        assert_eq!(moved[0].doc, id);
        assert_eq!(moved[0].generation, 0);
        assert!(rig.entry_for("a.qmd", &old_blob).is_empty());
        assert_eq!(rig.doc_id("a.qmd"), id, "no flip");
        assert_eq!(rig.index_changes_since(&before_heads), 0, "no index write");
        let st = rig.ctx.git_status();
        assert!(
            st.decisions
                .iter()
                .any(|d| d.kind == "moved-forward" && d.files == ["a.qmd"])
        );
    }
}

#[tokio::test]
async fn a_checkout_with_a_new_blob_creates_a_doc_and_flips_after_the_checkpoint() {
    for policy in BOTH {
        let rig = two_files(policy).await;
        make_other_branch(&rig, "# A\n\nother text\n");
        let old = rig.doc_id("a.qmd");
        rig.ctx
            .index()
            .set_capture(
                "a.qmd",
                &CaptureRef {
                    capture_doc_id: "cap".into(),
                    staleness: Some(false),
                    state: Some(CaptureState::Idle),
                    last_error: None,
                },
            )
            .unwrap();
        let fired = Arc::new(AtomicUsize::new(0));
        let f = fired.clone();
        rig.ctx.set_git_callback(Arc::new(move |_ctx, path| {
            assert!(path.ends_with("a.qmd"));
            f.fetch_add(1, Ordering::SeqCst);
        }));
        rig.ctx
            .git_epochs()
            .unwrap()
            .hooks
            .events
            .lock()
            .unwrap()
            .clear();

        rig.git(&["switch", "-q", "other"]);
        rig.settle().await;

        let new = rig.doc_id("a.qmd");
        assert_ne!(new, old, "{policy:?}");
        assert_eq!(rig.text("a.qmd").await, "# A\n\nother text\n");
        assert_eq!(rig.read("a.qmd"), "# A\n\nother text\n");
        let events = rig
            .ctx
            .git_epochs()
            .unwrap()
            .hooks
            .events
            .lock()
            .unwrap()
            .clone();
        let cp = events
            .iter()
            .position(|e| e == "checkpoint:a.qmd")
            .expect("checkpoint");
        let ix = events.iter().position(|e| e == "index").expect("index");
        assert!(cp < ix, "checkpoint before the index change: {events:?}");
        assert_eq!(
            rig.ctx.index().get_capture("a.qmd").unwrap().staleness,
            Some(true)
        );
        assert_eq!(fired.load(Ordering::SeqCst), 1);
        let blob = rig.blob_of("other", "a.qmd");
        let reg = rig.entry_for("a.qmd", &blob);
        assert_eq!(reg.len(), 1);
        assert_eq!(reg[0].doc, new);
        assert_eq!(reg[0].generation, 1, "max over the path plus one");
    }
}

#[tokio::test]
async fn switching_back_attaches_the_existing_canonical_doc() {
    for policy in BOTH {
        let rig = two_files(policy).await;
        make_other_branch(&rig, "# A\n\nother text\n");
        let original = rig.doc_id("a.qmd");
        rig.git(&["switch", "-q", "other"]);
        rig.settle().await;
        let entries_before = rig.view().entries.len();
        rig.git(&["switch", "-q", "main"]);
        rig.settle().await;
        assert_eq!(rig.doc_id("a.qmd"), original, "{policy:?}: no fork");
        assert_eq!(rig.read("a.qmd"), A);
        assert_eq!(rig.text("a.qmd").await, A, "no stray text");
        assert_eq!(rig.view().entries.len(), entries_before);
    }
}

#[tokio::test]
async fn a_late_edit_in_the_old_doc_never_reaches_the_new_doc_or_disk() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    make_other_branch(&rig, "# A\n\nother text\n");
    let old = rig.doc_id("a.qmd");
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    rig.edit_doc(&old, "# A\n\nstranded edit\n").await;
    rig.ctx.sync_all().await;
    assert_eq!(rig.text("a.qmd").await, "# A\n\nother text\n");
    assert_eq!(rig.read("a.qmd"), "# A\n\nother text\n");
}

#[tokio::test]
async fn files_git_removes_are_unlisted_and_relisted_in_one_index_change() {
    for policy in BOTH {
        let rig = two_files(policy).await;
        rig.git(&["switch", "-q", "-c", "other"]);
        rig.write("a.qmd", "# A\n\nother text\n");
        rig.git(&["rm", "-q", "b.qmd"]);
        rig.write("c.qmd", "# C\n");
        rig.git(&["add", "c.qmd"]);
        rig.git(&["commit", "-qam", "flip a, drop b, add c"]);
        rig.git(&["switch", "-q", "main"]);
        let b_doc = rig.doc_id("b.qmd");

        let before = rig.index_heads();
        rig.git(&["switch", "-q", "other"]);
        rig.settle().await;
        assert_eq!(
            rig.index_changes_since(&before),
            1,
            "{policy:?}: one change per switch"
        );
        assert!(!rig.ctx.index().has_file("b.qmd"), "unlisted");
        assert!(rig.ctx.index().has_file("c.qmd"), "new file listed");
        assert!(
            rig.view().entries.iter().any(|e| e.doc == b_doc),
            "the doc stays in the registry"
        );

        let before = rig.index_heads();
        rig.git(&["switch", "-q", "main"]);
        rig.settle().await;
        assert_eq!(rig.index_changes_since(&before), 1);
        assert_eq!(rig.doc_id("b.qmd"), b_doc, "relisted at the registry's doc");
        assert_eq!(rig.read("b.qmd"), B);
    }
}

#[tokio::test]
async fn binaries_compare_by_byte_hash_and_switch_back_to_the_old_doc() {
    let rig = Rig::new(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", A.as_bytes()), ("logo.png", &[1, 2, 3, 4, 5])],
    )
    .await;
    rig.git(&["switch", "-q", "-c", "other"]);
    std::fs::write(rig.dir.join("logo.png"), [9, 8, 7]).unwrap();
    rig.git(&["commit", "-qam", "new logo"]);
    rig.git(&["switch", "-q", "main"]);
    let original = rig.doc_id("logo.png");
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    let flipped = rig.doc_id("logo.png");
    assert_ne!(flipped, original);
    let h = rig.handle(&flipped).await;
    let bytes = h
        .with_document(|d| quarto_hub::resource::read_binary_content(d))
        .unwrap();
    assert_eq!(bytes, vec![9, 8, 7]);
    rig.git(&["switch", "-q", "main"]);
    rig.settle().await;
    assert_eq!(rig.doc_id("logo.png"), original);
    assert_eq!(
        std::fs::read(rig.dir.join("logo.png")).unwrap(),
        vec![1, 2, 3, 4, 5]
    );
}

// ---------------------------------------------------------------- arrival variants

/// Registers a doc under `other` carrying live edits that are not in git, then comes back to `other`.
async fn live_edits_on_other(rig: &Rig) -> String {
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    let doc = rig.doc_id("a.qmd");
    rig.edit_doc(&doc, "# A\n\nlive edit\n").await;
    rig.git(&["switch", "-q", "main"]);
    rig.settle().await;
    doc
}

#[tokio::test]
async fn writeback_joins_a_drifted_doc_and_writes_its_text_then_the_checkpoint() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    make_other_branch(&rig, "# A\n\nother text\n");
    let doc = live_edits_on_other(&rig).await;
    rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .events
        .lock()
        .unwrap()
        .clear();
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    assert_eq!(rig.doc_id("a.qmd"), doc, "joined the canonical doc");
    assert_eq!(
        rig.read("a.qmd"),
        "# A\n\nlive edit\n",
        "doc text written to disk"
    );
    let st = rig.ctx.git_status();
    assert!(
        st.decisions
            .iter()
            .any(|d| d.kind == "joined" && d.step.as_deref() == Some("5"))
    );
}

#[tokio::test]
async fn readonly_never_writes_the_disk_and_creates_a_doc_from_it() {
    let rig = two_files(DiskWritePolicy::ReadOnly).await;
    make_other_branch(&rig, "# A\n\nother text\n");
    let doc = live_edits_on_other(&rig).await;
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    assert_ne!(rig.doc_id("a.qmd"), doc);
    assert_eq!(rig.read("a.qmd"), "# A\n\nother text\n", "disk untouched");
    assert_eq!(rig.text("a.qmd").await, "# A\n\nother text\n");
}

#[tokio::test]
async fn colocated_jj_takes_the_step_5_fallback_and_registers_nothing_until_a_commit() {
    // The probe resolves `.jj/working_copy` once, at startup, so the marker exists from the first commit.
    let rig = Rig::new(
        DiskWritePolicy::WriteBack,
        &[
            ("a.qmd", A.as_bytes()),
            ("b.qmd", B.as_bytes()),
            (".jj/working_copy/marker", b""),
        ],
    )
    .await;
    make_other_branch(&rig, "# A\n\nother text\n");
    let blob = rig.blob_of("other", "a.qmd");
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    let seeded = rig.doc_id("a.qmd");
    assert_eq!(rig.text("a.qmd").await, "# A\n\nother text\n");
    assert!(rig.entry_for("a.qmd", &blob).is_empty(), "unregistered");
    assert!(
        rig.ctx
            .git_status()
            .decisions
            .iter()
            .any(|d| d.kind == "seeded" && d.step.as_deref() == Some("5")),
        "row 5 under jj seeds from the disk"
    );

    rig.write("a.qmd", "# A\n\nedited after\n");
    // The periodic pass leaves a just-written file for the next tick (G1); the edit must be synced before the
    // commit, or the decision finds the disk ahead of the baseline (row 5, which jj seeds anew).
    tokio::time::sleep(Duration::from_millis(700)).await;
    rig.ctx.sync_all().await;
    rig.git(&["commit", "-qam", "commit after"]);
    rig.settle().await;
    let new_blob = rig.blob_of("HEAD", "a.qmd");
    let reg = rig.entry_for("a.qmd", &new_blob);
    assert_eq!(reg.len(), 1);
    assert_eq!(reg[0].doc, seeded);
    assert_eq!(
        reg[0].generation, 1,
        "max plus one, since the old entry was absent"
    );
}

#[tokio::test]
async fn a_dirty_file_that_differs_from_doc_and_blob_gets_a_new_unregistered_doc_until_a_commit() {
    let main_text = "t1\n\nmid\n\nbottom\n";
    let other_text = "T1\n\nmid\n\nbottom\n";
    let rig = Rig::new(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", main_text.as_bytes())],
    )
    .await;
    rig.git(&["switch", "-q", "-c", "other"]);
    rig.write("a.qmd", other_text);
    rig.git(&["commit", "-qam", "other"]);
    // Visit `other` once so a canonical doc exists for its blob, then come back.
    rig.settle().await;
    rig.git(&["switch", "-q", "main"]);
    rig.settle().await;
    let blob = rig.blob_of("other", "a.qmd");
    let canonical = rig.entry_for("a.qmd", &blob)[0].doc.clone();

    // An uncommitted edit far from the change on `other`; `switch -m` merges it into the new tree.
    rig.write("a.qmd", "t1\n\nmid\n\nbottom edited\n");
    rig.git(&["switch", "-q", "-m", "other"]);
    rig.settle().await;
    let seeded = rig.doc_id("a.qmd");
    assert_ne!(
        seeded, canonical,
        "a new doc from disk, not the canonical one"
    );
    assert_eq!(rig.text("a.qmd").await, "T1\n\nmid\n\nbottom edited\n");
    assert_eq!(
        rig.entry_for("a.qmd", &blob).len(),
        1,
        "no new registration"
    );
    let st = rig.ctx.git_status();
    assert!(
        st.decisions
            .iter()
            .any(|d| d.kind == "seeded" && d.step.as_deref() == Some("6"))
    );

    // A commit-type decision registers it at max plus one.
    rig.ctx.sync_all().await;
    rig.git(&["commit", "-qam", "commit the merge"]);
    rig.settle().await;
    let committed = rig.blob_of("HEAD", "a.qmd");
    let reg = rig.entry_for("a.qmd", &committed);
    assert_eq!(reg.len(), 1);
    assert_eq!(reg[0].doc, seeded);
    assert!(reg[0].generation >= 2);
}

// ---------------------------------------------------------------- reset --hard and stash

// ---------------------------------------------------------------- startup, tracking off

#[tokio::test]
async fn startup_registers_clean_files_and_leaves_dirty_ones_alone() {
    let mut rig = Rig::build(
        DiskWritePolicy::WriteBack,
        &[
            ("a.qmd", A.as_bytes()),
            ("b.qmd", B.as_bytes()),
            ("logo.png", &[1, 2, 3]),
        ],
        GitTracking::Ignore,
        true,
    )
    .await;
    // Dirty b.qmd on disk, then start tracking.
    rig.write("b.qmd", "# B\n\ndirty\n");
    rig.restart_with(GitTracking::Track).await;

    let index = rig.ctx.index();
    let epochs = index.epochs_doc_id().expect("sidecar pointer");
    assert!(!epochs.is_empty());
    assert!(index.owner().is_none(), "the hub writes no owner key");
    let repo = index.repo_identity().expect("repo entry");
    assert_eq!(repo.roots.len(), 1);
    assert_eq!(repo.prefix, "");
    let view = rig.view();
    let a = rig.blob_of("HEAD", "a.qmd");
    let png = rig.blob_of("HEAD", "logo.png");
    assert_eq!(rig.entry_for("a.qmd", &a)[0].doc, rig.doc_id("a.qmd"));
    assert_eq!(
        rig.entry_for("logo.png", &png)[0].doc,
        rig.doc_id("logo.png")
    );
    assert!(
        view.entries.iter().all(|e| e.path != "b.qmd"),
        "dirty stays unregistered"
    );
    let count = view.entries.len();

    rig.restart().await;
    assert_eq!(
        rig.view().entries.len(),
        count,
        "a restart adds no duplicates"
    );
}

#[tokio::test]
async fn tracking_off_writes_no_git_keys() {
    let rig = Rig::build(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", A.as_bytes())],
        GitTracking::Ignore,
        true,
    )
    .await;
    assert!(rig.ctx.index().epochs_doc_id().is_none());
    assert!(rig.ctx.index().repo_identity().is_none());
    assert!(rig.ctx.index().owner().is_none());
    assert!(!rig.ctx.git_status().tracking);
    // The gate never closes without tracking.
    std::fs::write(rig.dir.join(".git/index.lock"), "").unwrap();
    let r = rig.ctx.sync_all().await;
    assert_eq!(r.skipped, 0);
}

// ---------------------------------------------------------------- generation, fork, canonical selection

#[tokio::test]
async fn a_doc_listed_under_another_path_is_forked_not_reused() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    make_other_branch(&rig, "# A\n\nother text\n");
    // Another peer registered a doc for (a.qmd, other-blob) that this hub also lists under c.qmd.
    let x = rig.ctx.git_epochs().unwrap();
    let _ = x;
    let repo = rig.ctx.repo();
    let mut doc = Automerge::new();
    doc.transact::<_, _, automerge::AutomergeError>(|tx| {
        let obj = tx.put_object(ROOT, "text", automerge::ObjType::Text)?;
        tx.update_text(&obj, "# A\n\nother text\n")?;
        Ok(())
    })
    .unwrap();
    let h = repo.create(doc).await.unwrap();
    let xid = h.document_id().to_string();
    rig.ctx.index().add_file("c.qmd", &xid).unwrap();
    let blob = rig.blob_of("other", "a.qmd");
    let ops = vec![RegistryOp::Put {
        key: registry::registry_key("a.qmd", &blob, &xid).unwrap(),
        generation: 5,
    }];
    rig.sidecar().with_document(|d| {
        d.transact::<_, _, automerge::AutomergeError>(|tx| {
            regdoc::apply_in(tx, &ops);
            Ok(())
        })
        .unwrap();
    });
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    let flipped = rig.doc_id("a.qmd");
    assert_ne!(flipped, xid, "forked");
    assert_eq!(rig.doc_id("c.qmd"), xid, "the other path keeps its doc");
    assert_eq!(rig.text("a.qmd").await, "# A\n\nother text\n");
    let reg = rig.entry_for("a.qmd", &blob);
    assert!(
        reg.iter().any(|e| e.doc == flipped && e.generation == 6),
        "{reg:?}"
    );
}

#[tokio::test]
async fn a_peer_registering_a_better_canonical_doc_re_attaches_and_a_retired_doc_stays() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = rig.doc_id("a.qmd");
    let blob = rig.blob_of("HEAD", "a.qmd");
    // Another peer's doc with the same text and a lower id at the same generation.
    let (xid, xh) = loop {
        let h = rig
            .ctx
            .repo()
            .create({
                let mut doc = Automerge::new();
                doc.transact::<_, _, automerge::AutomergeError>(|tx| {
                    let obj = tx.put_object(ROOT, "text", automerge::ObjType::Text)?;
                    tx.update_text(&obj, A)?;
                    Ok(())
                })
                .unwrap();
                doc
            })
            .await
            .unwrap();
        let id = h.document_id().to_string();
        if id < d {
            break (id, h);
        }
    };
    let _ = xh;
    let put = |doc: String| {
        vec![RegistryOp::Put {
            key: registry::registry_key("a.qmd", &blob, &doc).unwrap(),
            generation: 0,
        }]
    };
    rig.sidecar().with_document(|s| {
        s.transact::<_, _, automerge::AutomergeError>(|tx| {
            regdoc::apply_in(tx, &put(xid.clone()));
            Ok(())
        })
        .unwrap();
    });
    rig.settle().await;
    assert_eq!(rig.doc_id("a.qmd"), xid, "re-attached to the canonical doc");

    // Another peer retires the attached doc: this hub stays in it.
    let retire = vec![RegistryOp::Retire {
        key: registry::registry_key("a.qmd", &blob, &xid).unwrap(),
        generation: 0,
    }];
    rig.sidecar().with_document(|s| {
        s.transact::<_, _, automerge::AutomergeError>(|tx| {
            regdoc::apply_in(tx, &retire);
            Ok(())
        })
        .unwrap();
    });
    rig.settle().await;
    assert_eq!(
        rig.doc_id("a.qmd"),
        xid,
        "a doc another peer retired is left attached"
    );
}

// ---------------------------------------------------------------- failure, locks, status, paths

#[tokio::test]
async fn a_failed_attach_falls_back_to_ordinary_sync_for_that_file_only() {
    let rig = Rig::new(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", A.as_bytes()), ("b.qmd", B.as_bytes())],
    )
    .await;
    rig.git(&["switch", "-q", "-c", "other"]);
    rig.write("a.qmd", "# A\n\nother a\n");
    rig.write("b.qmd", "# B\n\nother b\n");
    rig.git(&["commit", "-qam", "both"]);
    rig.git(&["switch", "-q", "main"]);
    // Both files have an unavailable canonical doc on `other`.
    let a_blob = rig.blob_of("other", "a.qmd");
    let b_blob = rig.blob_of("other", "b.qmd");
    let ids = [unreachable_doc_id("x").await, unreachable_doc_id("y").await];
    let ops = vec![
        RegistryOp::Put {
            key: registry::registry_key("a.qmd", &a_blob, &ids[0]).unwrap(),
            generation: 3,
        },
        RegistryOp::Put {
            key: registry::registry_key("b.qmd", &b_blob, &ids[1]).unwrap(),
            generation: 3,
        },
    ];
    rig.sidecar().with_document(|s| {
        s.transact::<_, _, automerge::AutomergeError>(|tx| {
            regdoc::apply_in(tx, &ops);
            Ok(())
        })
        .unwrap();
    });
    let hooks = &rig.ctx.git_epochs().unwrap().hooks;
    hooks.attach_timeout_ms.store(200, Ordering::SeqCst);
    *hooks.fail_attach.lock().unwrap() = Some(Box::new(|p| p == "a.qmd"));
    let a_before = rig.doc_id("a.qmd");
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    assert_eq!(
        rig.doc_id("a.qmd"),
        a_before,
        "a.qmd falls back to ordinary sync"
    );
    assert_ne!(
        rig.doc_id("b.qmd"),
        ids[1],
        "b.qmd is created after the unavailable wait"
    );
    assert_eq!(rig.text("b.qmd").await, "# B\n\nother b\n");
}

#[tokio::test]
async fn unreachable_canonical_docs_wait_one_cap_not_one_per_doc() {
    let rig = Rig::new(
        DiskWritePolicy::WriteBack,
        &[
            ("a.qmd", A.as_bytes()),
            ("b.qmd", B.as_bytes()),
            ("c.qmd", b"# C\n"),
        ],
    )
    .await;
    rig.git(&["switch", "-q", "-c", "other"]);
    for (f, t) in [
        ("a.qmd", "# A2\n"),
        ("b.qmd", "# B2\n"),
        ("c.qmd", "# C2\n"),
    ] {
        rig.write(f, t);
    }
    rig.git(&["commit", "-qam", "all"]);
    rig.git(&["switch", "-q", "main"]);
    let mut ops = Vec::new();
    for f in ["a.qmd", "b.qmd", "c.qmd"] {
        let blob = rig.blob_of("other", f);
        let id = unreachable_doc_id("z").await;
        ops.push(RegistryOp::Put {
            key: registry::registry_key(f, &blob, &id).unwrap(),
            generation: 1,
        });
    }
    rig.sidecar().with_document(|s| {
        s.transact::<_, _, automerge::AutomergeError>(|tx| {
            regdoc::apply_in(tx, &ops);
            Ok(())
        })
        .unwrap();
    });
    rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .attach_timeout_ms
        .store(600, Ordering::SeqCst);
    rig.git(&["switch", "-q", "other"]);
    let t = now_ms();
    rig.ctx.git_tick_at(t).await;
    rig.ctx.git_tick_at(t + 1_100).await;
    // A count, not a clock (the wall-clock version failed on a loaded Windows host, GE-17): the fetches overlap, so all
    // three were in flight together. One after another would peak at 1, and the wait would be three caps, not one.
    let hooks = &rig.ctx.git_epochs().unwrap().hooks;
    assert_eq!(
        hooks.attach_max_in_flight.load(Ordering::SeqCst),
        3,
        "the three unreachable docs are fetched concurrently"
    );
    assert_eq!(hooks.attach_in_flight.load(Ordering::SeqCst), 0);
    assert_eq!(rig.text("c.qmd").await, "# C2\n");
}

#[tokio::test]
async fn the_status_accessor_reports_gate_state_and_keeps_twenty_decisions() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let st = rig.ctx.git_status();
    assert!(st.tracking && !st.paused && !st.pending && st.markers.is_empty());
    std::fs::write(rig.dir.join(".git/index.lock"), "").unwrap();
    let st = rig.ctx.git_status();
    assert!(st.paused && st.pending);
    assert_eq!(st.markers, vec!["index.lock".to_string()]);
    std::fs::remove_file(rig.dir.join(".git/index.lock")).unwrap();
    rig.settle().await;
    for i in 0..25 {
        rig.write("a.qmd", &format!("# A\n\nedit {i}\n"));
        rig.ctx.sync_all().await;
        rig.git(&["commit", "-qam", &format!("c{i}")]);
        rig.settle().await;
    }
    let st = rig.ctx.git_status();
    assert_eq!(st.decisions.len(), 20);
    assert!(st.decisions.iter().all(|d| d.kind == "moved-forward"));
}

/// GE-18 review finding 1: committing `b.qmd` while `a.qmd` carries an unsynced disk edit makes `a.qmd` a
/// candidate in a commit-verdict batch. Its blob did not change, so the registry must keep its entry.
#[tokio::test]
async fn committing_one_file_keeps_the_registry_entry_of_an_unsynced_dirty_file() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let a_blob = rig.blob_of("HEAD", "a.qmd");
    assert_eq!(rig.entry_for("a.qmd", &a_blob).len(), 1);

    rig.write("b.qmd", "# B\n\nedited b\n");
    rig.ctx.sync_all().await;
    rig.write("a.qmd", "# A\n\nunsynced edit\n");
    rig.git(&["add", "b.qmd"]);
    rig.git(&["commit", "-qm", "edit b"]);
    rig.settle().await;

    let st = rig.ctx.git_status();
    assert!(
        st.decisions.iter().any(|d| d.kind == "moved-forward"),
        "expected a commit decision: {:?}",
        st.decisions
    );
    assert_eq!(
        rig.entry_for("a.qmd", &a_blob).len(),
        1,
        "a.qmd did not move, so its registry entry must survive"
    );
}

#[tokio::test]
async fn a_held_decision_stays_pending_for_tests_to_inspect() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    make_other_branch(&rig, "# A\n\nother text\n");
    let hooks = &rig.ctx.git_epochs().unwrap().hooks;
    hooks.hold_decisions.store(true, Ordering::SeqCst);
    let old = rig.doc_id("a.qmd");
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    assert_eq!(rig.doc_id("a.qmd"), old, "no decision while held");
    assert!(rig.ctx.git_status().pending);
    hooks.hold_decisions.store(false, Ordering::SeqCst);
    rig.settle().await;
    assert_ne!(rig.doc_id("a.qmd"), old);
}

#[tokio::test]
async fn the_hubs_own_writes_do_not_restart_the_quiet_window() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    make_other_branch(&rig, "# A\n\nother text\n");
    let old = rig.doc_id("a.qmd");
    // The disk file equals the checkpoint hash: an event for it is the hub's own write.
    let own = rig.dir.join("b.qmd");
    rig.git(&["switch", "-q", "other"]);
    let t = now_ms();
    rig.ctx.git_tick_at(t).await;
    rig.ctx.git_note_activity_at(&own, t + 900).await;
    rig.ctx.git_tick_at(t + 1_100).await;
    assert_ne!(rig.doc_id("a.qmd"), old, "the decision was not postponed");

    // Control: an event for a file the hub did not write restarts the window.
    rig.git(&["switch", "-q", "main"]);
    rig.write("b.qmd", "# B\n\nsomeone else typed\n");
    let t = now_ms();
    rig.ctx.git_tick_at(t).await;
    rig.ctx.git_note_activity_at(&own, t + 900).await;
    rig.ctx.git_tick_at(t + 1_100).await;
    assert!(
        rig.ctx.git_status().pending,
        "an event for a file the hub did not write restarts the window"
    );
}

/// Links `link` to `target`; returns false where the platform has no cheap symlink (the junction case is a
/// Windows run, GE-15).
#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[cfg(not(unix))]
fn link_dir(_target: &Path, _link: &Path) -> bool {
    false
}

#[tokio::test]
async fn hostile_index_keys_are_rejected_and_nothing_is_written_through_them() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let id = rig.doc_id("a.qmd");
    let outside = TempDir::new().unwrap();
    let outside_dir = outside.path().canonicalize().unwrap();
    let mut keys: Vec<String> = [
        "../x",
        ".git/hooks/h",
        ".quarto-hub/x",
        ".vscode/tasks.json",
        "a/../../x",
        "C:\\x",
        "a\\b",
        ".git./x",
    ]
    .iter()
    .map(|k| k.to_string())
    .collect();
    let linked = link_dir(&outside_dir, &rig.dir.join("link"));
    if linked {
        keys.push("link/x.qmd".to_string());
    }
    for k in &keys {
        rig.ctx.index().add_file(k, &id).unwrap();
    }
    let r = rig.ctx.sync_all().await;
    assert_eq!(
        r.rejected,
        keys.len(),
        "every hostile key is rejected: {keys:?}"
    );
    assert!(
        std::fs::read_dir(&outside_dir).unwrap().next().is_none(),
        "nothing written through the link"
    );
    assert!(!rig.dir.join(".git/hooks/h").exists());
    assert!(!rig.dir.join(".vscode").exists());
}

#[tokio::test]
async fn an_unreadable_file_is_skipped_and_the_others_sync() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    *rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .fail_read
        .lock()
        .unwrap() = Some(Box::new(|p| {
        (p == "a.qmd").then_some(std::io::ErrorKind::PermissionDenied)
    }));
    rig.write("a.qmd", "# A\n\nlocked edit\n");
    rig.write("b.qmd", "# B\n\nfree edit\n");
    let r = rig.ctx.sync_all().await;
    assert_eq!(r.errors.len(), 1);
    assert_eq!(r.errors[0].file_path, "a.qmd");
    assert_eq!(rig.text("a.qmd").await, A, "the doc is untouched");
    assert_eq!(
        rig.read("a.qmd"),
        "# A\n\nlocked edit\n",
        "the file is untouched"
    );
    assert_eq!(rig.text("b.qmd").await, "# B\n\nfree edit\n");
    assert!(rig.ctx.index().has_file("a.qmd"));
    let _ = blob_id(b"");
}

// ---------------------------------------------------------------- participation (R1)

const F: &str = "# F\n\nfiltered text\n";

#[tokio::test]
async fn a_checkout_across_a_filtered_file_creates_no_seeded_doc_and_no_flip() {
    for policy in BOTH {
        let rig = Rig::new(
            policy,
            &[
                (".gitattributes", b"f.qmd filter=fake\n"),
                ("a.qmd", A.as_bytes()),
                ("f.qmd", F.as_bytes()),
            ],
        )
        .await;
        rig.git(&["config", "filter.fake.clean", "cat"]);
        rig.git(&["config", "filter.fake.smudge", "cat"]);
        rig.settle().await;
        let id = rig.doc_id("f.qmd");
        assert!(
            rig.view().entries.iter().all(|e| e.path != "f.qmd"),
            "{policy:?}: a filtered file is never registered"
        );

        rig.git(&["switch", "-q", "-c", "other"]);
        rig.write("f.qmd", "# F\n\nother filtered text\n");
        rig.git(&["commit", "-qam", "other f"]);
        rig.git(&["switch", "-q", "main"]);
        rig.settle().await;
        rig.git(&["switch", "-q", "other"]);
        rig.settle().await;

        assert_eq!(
            rig.doc_id("f.qmd"),
            id,
            "{policy:?}: no flip, no seeded doc"
        );
        assert!(rig.view().entries.iter().all(|e| e.path != "f.qmd"));
        // The periodic pass leaves a file written in the last 500 ms for the next pass (G1).
        tokio::time::sleep(Duration::from_millis(600)).await;
        rig.ctx.sync_all().await;
        assert_eq!(
            rig.text("f.qmd").await,
            "# F\n\nother filtered text\n",
            "the file syncs as an ordinary file"
        );
    }
}

#[tokio::test]
async fn a_file_that_only_gained_an_excluding_attribute_is_not_unlisted() {
    for policy in BOTH {
        let rig = two_files(policy).await;
        let a = rig.doc_id("a.qmd");
        rig.write(".gitattributes", "*.qmd filter=fake\n");
        rig.git(&["add", ".gitattributes"]);
        rig.git(&["commit", "-qm", "exclude qmd files"]);
        rig.settle().await;
        assert!(rig.ctx.index().has_file("a.qmd"), "{policy:?}");
        assert!(rig.ctx.index().has_file("b.qmd"), "{policy:?}");
        assert_eq!(rig.doc_id("a.qmd"), a);
    }
}

/// Decision-neutral index rewrites (GS-19b): the index stat is a gate trigger, so each of these makes the
/// gate pending and decides after the quiet window. Nothing may be recorded or flipped.
#[tokio::test]
async fn an_index_rewrite_that_changes_no_file_decides_quietly() {
    for how in [
        "git add of an unrelated new file",
        "git status after an mtime change",
    ] {
        let rig = two_files(DiskWritePolicy::WriteBack).await;
        rig.settle().await;
        let ids = (rig.doc_id("a.qmd"), rig.doc_id("b.qmd"));
        let text_before = rig.text("a.qmd").await;
        let decisions_before = rig.ctx.git_status().decisions.len();
        // Git cannot see a change that lands within the index's own timestamp tick.
        std::thread::sleep(std::time::Duration::from_millis(1_100));
        if how.starts_with("git add") {
            rig.write("unrelated.txt", "x\n");
            rig.git(&["add", "unrelated.txt"]);
        } else {
            let f = std::fs::OpenOptions::new()
                .write(true)
                .open(rig.dir.join("b.qmd"))
                .unwrap();
            f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
                .unwrap();
            drop(f);
            rig.git(&["status", "--short"]);
        }
        let st = rig.ctx.git_status();
        assert!(st.pending, "{how}: the index stat makes the gate pending");
        assert!(!st.paused, "{how}");
        rig.settle().await;
        let st = rig.ctx.git_status();
        assert!(!st.pending, "{how}: decided after the quiet window");
        assert_eq!(
            st.decisions.len(),
            decisions_before,
            "{how}: no decision record"
        );
        assert_eq!((rig.doc_id("a.qmd"), rig.doc_id("b.qmd")), ids, "{how}");
        assert_eq!(rig.text("a.qmd").await, text_before, "{how}");
        // The ordinary sync still runs afterward.
        rig.edit_doc(&ids.0, "# A\n\nlater edit\n").await;
        rig.ctx.sync_all().await;
        assert_eq!(rig.read("a.qmd"), "# A\n\nlater edit\n", "{how}");
    }
}

// ---------------------------------------------------------------- GS-6a-1: the per-file decision

/// The rows of the last logged decision, as `(path, row)` for the named paths.
fn last_rows(rig: &Rig) -> Vec<(String, String)> {
    rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .rows
        .lock()
        .unwrap()
        .last()
        .cloned()
        .unwrap_or_default()
}

fn row_of(rig: &Rig, path: &str) -> String {
    last_rows(rig)
        .into_iter()
        .find(|(p, _)| p == path)
        .map_or_else(|| "(no decision)".to_string(), |(_, r)| r)
}

/// V1b: a collaborator edit pending in the doc plus an unsynced disk edit, then `git switch -c`.
#[tokio::test]
async fn a_pending_remote_edit_and_an_unsynced_disk_edit_both_survive_a_branch_creation() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let doc = rig.doc_id("a.qmd");
    rig.edit_doc(&doc, "# A collab\n\nmain text\n").await;
    rig.write("a.qmd", "# A\n\nmain text\nuser edit\n");
    rig.git(&["switch", "-q", "-c", "topic"]);
    rig.settle().await;
    assert_eq!(row_of(&rig, "a.qmd"), "1", "blob unchanged, disk edited");
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    rig.ctx.sync_all().await;
    rig.ctx.sync_all().await;
    let on_disk = rig.read("a.qmd");
    let in_doc = rig.text("a.qmd").await;
    for (what, t) in [("disk", &on_disk), ("doc", &in_doc)] {
        assert!(
            t.contains("collab"),
            "{what} lost the collaborator edit: {t:?}"
        );
        assert!(t.contains("user edit"), "{what} lost the user edit: {t:?}");
    }
}

/// V1b sub-case: only the collaborator edit is pending; disk equals the checkpoint.
#[tokio::test]
async fn a_pending_remote_edit_alone_reaches_disk_after_a_branch_creation() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let doc = rig.doc_id("a.qmd");
    rig.edit_doc(&doc, "# A collab\n\nmain text\n").await;
    rig.git(&["switch", "-q", "-c", "topic"]);
    rig.settle().await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    rig.ctx.sync_all().await;
    assert_eq!(rig.read("a.qmd"), "# A collab\n\nmain text\n");
}

/// The row log: a plain commit is row 3, an untouched file is `-`, an edited file with an unchanged blob is row 1.
#[tokio::test]
async fn the_row_log_records_a_row_per_participating_file_and_dash_for_non_candidates() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    rig.write("a.qmd", "# A\n\ncommitted\n");
    rig.ctx.sync_all().await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    rig.ctx.sync_all().await;
    rig.git(&["commit", "-qam", "edit a"]);
    rig.settle().await;
    assert_eq!(row_of(&rig, "a.qmd"), "3");
    assert_eq!(row_of(&rig, "b.qmd"), "-");
    let n = rig
        .ctx
        .git_epochs()
        .unwrap()
        .hooks
        .rows
        .lock()
        .unwrap()
        .len();
    // A decision with no candidate logs nothing and leaves the last group alone.
    std::thread::sleep(Duration::from_millis(1_100));
    rig.write("unrelated.txt", "x\n");
    rig.git(&["add", "unrelated.txt"]);
    rig.settle().await;
    assert_eq!(
        rig.ctx
            .git_epochs()
            .unwrap()
            .hooks
            .rows
            .lock()
            .unwrap()
            .len(),
        n
    );
    assert_eq!(row_of(&rig, "a.qmd"), "3");
}

/// Row 2 (`reset --hard` and `git stash`): the document stays, and a `discarded` decision is recorded.
#[tokio::test]
async fn reset_hard_and_stash_keep_the_owners_document_and_record_a_discard() {
    for use_stash in [false, true] {
        let rig = two_files(DiskWritePolicy::WriteBack).await;
        let d = rig.doc_id("a.qmd");
        rig.edit_doc(&d, "# A\n\nbrowser edit\n").await;
        rig.ctx.sync_all().await;
        assert_eq!(rig.read("a.qmd"), "# A\n\nbrowser edit\n");
        if use_stash {
            rig.git(&["stash"]);
        } else {
            rig.git(&["reset", "--hard"]);
        }
        rig.settle().await;
        assert_eq!(row_of(&rig, "a.qmd"), "2", "stash={use_stash}");
        assert_eq!(
            rig.doc_id("a.qmd"),
            d,
            "the same document, stash={use_stash}"
        );
        let st = rig.ctx.git_status();
        let rec = st
            .decisions
            .iter()
            .find(|r| r.kind == "discarded")
            .expect("a discarded record");
        assert_eq!(rec.files, vec!["a.qmd".to_string()]);
        assert!(!st.decisions.iter().any(|r| r.kind == "retired"));
    }
}

/// A file that was never synced has no usable baseline (decision AK): row 5 when the disk equals the blob, row 6
/// otherwise, and it gets a document either way.
#[tokio::test]
async fn a_file_with_no_checkpoint_is_row_5_or_row_6_and_gets_a_document() {
    for (dirty, want_row) in [(false, "5"), (true, "6")] {
        for policy in BOTH {
            let rig = two_files(policy).await;
            make_other_branch(&rig, "# A other\n\nmain text\n");
            rig.settle().await;
            let g = rig.ctx.git_epochs().unwrap();
            g.hooks
                .forget_checkpoint
                .lock()
                .unwrap()
                .push("a.qmd".into());
            rig.git(&["switch", "-q", "other"]);
            if dirty {
                rig.write("a.qmd", "# A other\n\nlocal change\n");
            }
            rig.settle().await;
            assert_eq!(row_of(&rig, "a.qmd"), want_row, "dirty={dirty} {policy:?}");
            let new_doc = rig.doc_id("a.qmd");
            let text = if dirty {
                "# A other\n\nlocal change\n"
            } else {
                "# A other\n\nmain text\n"
            };
            assert_eq!(rig.text("a.qmd").await, text, "dirty={dirty} {policy:?}");
            let blob = rig.blob_of("other", "a.qmd");
            let registered = rig
                .entry_for("a.qmd", &blob)
                .iter()
                .any(|e| e.doc == new_doc);
            if dirty {
                assert!(!registered, "row 6 stays unregistered ({policy:?})");
            }
        }
    }
}

/// A file the decision dropped (unreadable) keeps its old blob, so the next decision still sees the blob change
/// and takes row 5, not row 2 (decision AU, F-91).
#[tokio::test]
async fn a_dropped_file_is_decided_again_as_row_5() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    make_other_branch(&rig, "# A other\n\nmain text\n");
    rig.settle().await;
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let f2 = fail.clone();
    *rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .fail_read
        .lock()
        .unwrap() = Some(Box::new(move |p| {
        (f2.load(Ordering::SeqCst) && p == "a.qmd").then_some(std::io::ErrorKind::PermissionDenied)
    }));
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    // The dropped file is no candidate, so no decision logs a row for it.
    assert_ne!(row_of(&rig, "a.qmd"), "5", "dropped");
    fail.store(false, Ordering::SeqCst);
    let groups = rig
        .ctx
        .git_epochs()
        .unwrap()
        .hooks
        .rows
        .lock()
        .unwrap()
        .len();
    // A branch creation writes a reflog entry, so the decision is not quiet. (A bare `git add` is quiet until
    // GS-6a-2 replaces the early return of `apply_decision`.)
    rig.git(&["switch", "-q", "-c", "third"]);
    rig.settle().await;
    assert!(
        rig.ctx
            .git_epochs()
            .unwrap()
            .hooks
            .rows
            .lock()
            .unwrap()
            .len()
            > groups,
        "a decision ran"
    );
    assert_eq!(row_of(&rig, "a.qmd"), "5");
    assert!(
        !rig.ctx
            .git_status()
            .decisions
            .iter()
            .any(|d| d.kind == "discarded")
    );
}

/// Decision BF (F-131): an ordinary sync between the failed decision and the repeated one must not merge git's text
/// into the old document. The guard is GS-6a-2's.
#[tokio::test]
#[ignore = "GS-6a-2: decision BF guard"]
async fn ordinary_sync_leaves_a_dropped_file_alone() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = rig.doc_id("a.qmd");
    make_other_branch(&rig, "# A other\n\nmain text\n");
    rig.settle().await;
    *rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .fail_read
        .lock()
        .unwrap() = Some(Box::new(|p| {
        (p == "a.qmd").then_some(std::io::ErrorKind::PermissionDenied)
    }));
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    *rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .fail_read
        .lock()
        .unwrap() = None;
    tokio::time::sleep(Duration::from_millis(700)).await;
    rig.ctx.sync_all().await;
    assert_eq!(
        rig.text("a.qmd").await,
        A,
        "git's text was not merged into the old document"
    );
    assert_eq!(rig.doc_id("a.qmd"), d);
}

/// A failed attach (a canonical document exists) keeps the old blob, so the file is decided again.
#[tokio::test]
async fn a_failed_attach_leaves_the_attachment_so_the_file_is_decided_again() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    make_other_branch(&rig, "# A other\n\nmain text\n");
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    rig.git(&["switch", "-q", "main"]);
    rig.settle().await;
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let f2 = fail.clone();
    *rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .fail_attach
        .lock()
        .unwrap() = Some(Box::new(move |p| f2.load(Ordering::SeqCst) && p == "a.qmd"));
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    fail.store(false, Ordering::SeqCst);
    let groups = rig
        .ctx
        .git_epochs()
        .unwrap()
        .hooks
        .rows
        .lock()
        .unwrap()
        .len();
    // A branch creation writes a reflog entry, so the decision is not quiet. (A bare `git add` is quiet until
    // GS-6a-2 replaces the early return of `apply_decision`.)
    rig.git(&["switch", "-q", "-c", "third"]);
    rig.settle().await;
    assert!(
        rig.ctx
            .git_epochs()
            .unwrap()
            .hooks
            .rows
            .lock()
            .unwrap()
            .len()
            > groups,
        "a decision ran"
    );
    assert_eq!(
        row_of(&rig, "a.qmd"),
        "5",
        "decided again after the failed attach"
    );
}

/// Moved here from GS-19a (F-144): a file that gained a filter attribute keeps its attachment, so a later removal
/// by git still unlists it.
#[tokio::test]
async fn a_file_that_gained_a_filter_attribute_and_is_later_removed_by_git_is_unlisted() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    rig.git(&["config", "filter.fake.clean", "cat"]);
    rig.git(&["config", "filter.fake.smudge", "cat"]);
    let a = rig.doc_id("a.qmd");
    rig.write(".gitattributes", "a.qmd filter=fake\n");
    rig.git(&["add", ".gitattributes"]);
    rig.git(&["commit", "-qm", "exclude a"]);
    rig.settle().await;
    assert_eq!(rig.ctx.index().get_file("a.qmd"), Some(a.clone()));
    assert!(rig.ctx.index().has_file("b.qmd"));
    rig.git(&["rm", "-q", "a.qmd"]);
    rig.git(&["commit", "-qm", "remove a"]);
    rig.settle().await;
    assert_eq!(rig.ctx.index().get_file("a.qmd"), None);
    assert!(rig.ctx.index().has_file("b.qmd"));
    let blob = blob_id(A.as_bytes());
    assert!(
        rig.entry_for("a.qmd", &blob).iter().any(|e| e.doc == a),
        "the registry keeps the doc"
    );
}

/// Row 5 does not reach the retire arms (F-148). (a) the own canonical document equals the blob: same document.
/// (b) the document was edited, so it differs from the disk git wrote: same document, the disk gets its text,
/// a `joined` record and no `retired` record.
#[tokio::test]
async fn row_5_never_retires_and_a_canonical_own_document_stays_attached() {
    for edited in [false, true] {
        let rig = two_files(DiskWritePolicy::WriteBack).await;
        make_other_branch(&rig, "# A other\n\nmain text\n");
        let main_doc = rig.doc_id("a.qmd");
        rig.git(&["switch", "-q", "other"]);
        rig.settle().await;
        let other_doc = rig.doc_id("a.qmd");
        assert_ne!(other_doc, main_doc);
        rig.git(&["switch", "-q", "main"]);
        rig.settle().await;
        assert_eq!(rig.doc_id("a.qmd"), main_doc, "back on the canonical doc");
        if edited {
            // Edit the document held for `other`'s blob, then switch back to it with git rewriting the disk.
            rig.edit_doc(&other_doc, "# A other\n\nlive edit\n").await;
            rig.git(&["switch", "-q", "other"]);
            rig.settle().await;
            assert_eq!(row_of(&rig, "a.qmd"), "5");
            assert_eq!(rig.doc_id("a.qmd"), other_doc, "the same doc");
            assert_eq!(rig.read("a.qmd"), "# A other\n\nlive edit\n");
            let st = rig.ctx.git_status();
            assert!(st.decisions.iter().any(|d| d.kind == "joined"));
            assert!(!st.decisions.iter().any(|d| d.kind == "retired"));
        } else {
            rig.git(&["switch", "-q", "other"]);
            rig.settle().await;
            assert_eq!(row_of(&rig, "a.qmd"), "5");
            assert_eq!(rig.doc_id("a.qmd"), other_doc);
            assert!(
                !rig.ctx
                    .git_status()
                    .decisions
                    .iter()
                    .any(|d| d.kind == "retired")
            );
        }
    }
}
