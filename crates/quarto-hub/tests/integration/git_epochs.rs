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

use super::support::{Rig, git, text_of, unreachable_doc_id};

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
        if policy == DiskWritePolicy::ReadOnly {
            // GS-6a-3: under ReadOnly the arrival creates and flips but leaves the document unregistered.
            assert!(reg.is_empty(), "{reg:?}");
        } else {
            assert_eq!(reg.len(), 1);
            assert_eq!(reg[0].doc, new);
            assert_eq!(reg[0].generation, 1, "max over the path plus one");
        }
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
            .any(|d| d.kind == "joined" && d.row == "5")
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
            .any(|d| d.kind == "seeded" && d.row == "5"),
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
            .any(|d| d.kind == "seeded" && d.row == "6")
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
async fn a_peer_registering_a_better_canonical_doc_re_attaches() {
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
    // A commit's decision has a row and no arrival.
    assert!(
        st.decisions
            .iter()
            .all(|d| !d.row.is_empty() && d.arrival.is_none())
    );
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

/// Plants checkpoint heads that no change in the document's history has, leaving the content hash alone (so the
/// startup sync and every later sync take the unchanged early exit and never merge the disk themselves).
fn plant_unknown_heads(doc_key: String) -> impl FnOnce(&Path) {
    move |data: &Path| {
        let file = data.join("sync-state.json");
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let cp = v["documents"][doc_key.as_str()]
            .as_object_mut()
            .expect("the doc has a checkpoint");
        cp.insert(
            "last_sync_heads".into(),
            serde_json::json!(["ab".repeat(32)]),
        );
        std::fs::write(&file, serde_json::to_string(&v).unwrap()).unwrap();
    }
}

/// Runs the discard scenario: the doc is ahead of the git blob, `git reset --hard` discards, and (when `dirty`) the
/// author then edits the file. With a usable checkpoint the rows are 2 (clean) and 1 (dirty); with none they are
/// 5 and 6. Returns the rig, the old doc id, its text and its heads before the decision.
async fn discard_scenario(
    policy: DiskWritePolicy,
    dirty: bool,
    tamper: bool,
) -> (Rig, String, String, Vec<automerge::ChangeHash>) {
    let mut rig = two_files(policy).await;
    let old_doc = dirty_synced_for(&rig, policy).await;
    if tamper {
        let key = old_doc.trim_start_matches("automerge:").to_string();
        rig.restart_after(plant_unknown_heads(key)).await;
    }
    let old_text = rig.text("a.qmd").await;
    let old_heads = rig.handle(&old_doc).await.with_document(|d| d.get_heads());
    rig.git(&["reset", "--hard", "-q"]);
    if dirty {
        // No `sync_all` between the restart and the decision: the periodic sync is off in the rig.
        rig.write("a.qmd", "# A\n\nlocal change\n");
    }
    rig.settle().await;
    (rig, old_doc, old_text, old_heads)
}

/// A browser edit that reaches the checkpoint: under `WriteBack` the disk gets it too.
async fn dirty_synced_for(rig: &Rig, policy: DiskWritePolicy) -> String {
    let d = rig.doc_id("a.qmd");
    rig.edit_doc(&d, "# A\n\nbrowser edit\n").await;
    rig.ctx.sync_all().await;
    if policy == DiskWritePolicy::WriteBack {
        assert_eq!(rig.read("a.qmd"), "# A\n\nbrowser edit\n");
    }
    d
}

/// Decisions H and U: a checkpoint whose heads are missing from the document's history is no usable baseline, so
/// the file is row 5 when the disk equals the blob and row 6 otherwise, and the decision never merges the disk into
/// the document.
#[tokio::test]
async fn a_checkpoint_whose_heads_are_not_in_the_history_is_no_usable_baseline() {
    for (dirty, want_row) in [(false, "5"), (true, "6")] {
        let (rig, old_doc, old_text, old_heads) =
            discard_scenario(DiskWritePolicy::WriteBack, dirty, true).await;
        assert_eq!(row_of(&rig, "a.qmd"), want_row, "dirty={dirty}");
        let cur = rig.handle(&old_doc).await;
        assert_eq!(
            text_of(&cur),
            old_text,
            "the decision never merges the disk into the document (dirty={dirty})"
        );
        assert_eq!(
            cur.with_document(|d| d.get_heads()),
            old_heads,
            "the document's heads are unchanged (dirty={dirty})"
        );
    }
}

/// A valid checkpoint (heads in the history) stays usable: the same scenario without the tamper is row 2 (clean)
/// and row 1 (an author edit).
#[tokio::test]
async fn a_valid_checkpoint_stays_usable() {
    for (dirty, want_row) in [(false, "2"), (true, "1")] {
        let (rig, ..) = discard_scenario(DiskWritePolicy::WriteBack, dirty, false).await;
        assert_eq!(row_of(&rig, "a.qmd"), want_row, "dirty={dirty}");
    }
}

/// Decision H under `ReadOnly`: a document ahead of the disk records a checkpoint that pairs the current heads with
/// the disk hash, so the text at the heads does not hash to the checkpoint. The check never compares the hash, so
/// the baseline stays usable: an author edit is row 1, not row 6 (a pinning test: it passes before and after).
#[tokio::test]
async fn a_readonly_checkpoint_that_pairs_current_heads_with_the_disk_hash_stays_usable() {
    let (rig, ..) = discard_scenario(DiskWritePolicy::ReadOnly, true, false).await;
    assert_eq!(row_of(&rig, "a.qmd"), "1");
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
/// into the old document. The full version (the guard, the latch, two causes) is
/// `a_stale_blob_file_is_not_merged_by_ordinary_sync` in the GS-6a-2 section below.
#[tokio::test]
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

/// Row 5 keeps the own document attached. (a) the own canonical document equals the blob: same document.
/// (b) the document was edited, so it differs from the disk git wrote: same document, the disk gets its text,
/// and a `joined` record.
#[tokio::test]
async fn row_5_keeps_a_canonical_own_document_attached() {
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
        } else {
            rig.git(&["switch", "-q", "other"]);
            rig.settle().await;
            assert_eq!(row_of(&rig, "a.qmd"), "5");
            assert_eq!(rig.doc_id("a.qmd"), other_doc);
        }
    }
}

// ---------------------------------------------------------------- GS-6a-2: the row 2 merge and the disk-event backstop

/// `skip_file` leaves a file written in the last 500 ms alone for 2 s after the gate closed, so a sync right after a
/// decision or a write would skip it for the wrong reason. The fake clock does not move `skip_file`'s reads.
async fn past_the_mtime_skip() {
    tokio::time::sleep(Duration::from_millis(1_500)).await;
}

fn requested(rig: &Rig) -> usize {
    rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .decisions_requested
        .load(Ordering::SeqCst)
}

fn discards(rig: &Rig) -> usize {
    rig.ctx
        .git_status()
        .decisions
        .iter()
        .filter(|d| d.kind == "discarded")
        .count()
}

fn records(rig: &Rig) -> usize {
    rig.ctx.git_status().decisions.len()
}

/// A browser edit that is synced to the disk, so the checkpoint is the edit and the disk differs from the blob.
async fn dirty_synced(rig: &Rig) -> String {
    let d = rig.doc_id("a.qmd");
    rig.edit_doc(&d, "# A\n\nbrowser edit\n").await;
    rig.ctx.sync_all().await;
    assert_eq!(
        rig.read("a.qmd"),
        "# A\n\nbrowser edit\n",
        "edit synced to disk"
    );
    d
}

/// F-1 (decision S): `git restore` and `git checkout -- file` write no reflog entry and no marker. The disk-event
/// backstop reaches row 2 for them, and the decision merges the owner's deletion into the same document.
#[tokio::test]
async fn a_discard_by_restore_or_checkout_reaches_row_2_and_merges_the_deletion() {
    for cmd in [
        &["stash"][..],
        &["restore", "a.qmd"][..],
        &["checkout", "--", "a.qmd"][..],
    ] {
        let rig = two_files(DiskWritePolicy::WriteBack).await;
        let d = dirty_synced(&rig).await;
        rig.git(cmd);
        past_the_mtime_skip().await;
        rig.ctx.sync_all().await;
        rig.settle().await;
        assert_eq!(row_of(&rig, "a.qmd"), "2", "{cmd:?}");
        past_the_mtime_skip().await;
        rig.ctx.sync_all().await;
        assert_eq!(rig.doc_id("a.qmd"), d, "{cmd:?}: the same document");
        assert_eq!(discards(&rig), 1, "{cmd:?}: exactly one discarded record");
        assert_eq!(
            rig.text("a.qmd").await,
            A,
            "{cmd:?}: the deletion is in the document"
        );
        assert_eq!(rig.read("a.qmd"), A, "{cmd:?}");
    }
}

/// The backstop alone: no git command at all, so the index and the reflog are untouched.
#[tokio::test]
async fn overwriting_a_synced_file_with_the_blob_text_requests_one_decision() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = dirty_synced(&rig).await;
    std::fs::write(rig.dir.join("a.qmd"), A).unwrap();
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    assert_eq!(requested(&rig), 1, "the backstop asked for a decision");
    rig.settle().await;
    assert_eq!(row_of(&rig, "a.qmd"), "2");
    assert_eq!(rig.doc_id("a.qmd"), d);
    assert_eq!(rig.text("a.qmd").await, A, "the deletion merged once");
    assert_eq!(discards(&rig), 1);
    // No loop after a successful decision: further ticks record and request nothing.
    for _ in 0..10 {
        past_the_mtime_skip_short().await;
        rig.ctx.sync_all().await;
        rig.settle().await;
    }
    assert_eq!(requested(&rig), 1, "no further request");
    assert_eq!(discards(&rig), 1, "no further record");
    assert_eq!(rig.text("a.qmd").await, A);
}

async fn past_the_mtime_skip_short() {
    tokio::time::sleep(Duration::from_millis(20)).await;
}

#[derive(Debug, Clone, Copy)]
enum Seam {
    NoSidecar,
    FailRead,
    FailCatBlobs,
    MissingBlob,
    FailAttach,
}

fn install(rig: &Rig, seam: Seam) {
    let g = rig.ctx.git_epochs().unwrap();
    match seam {
        Seam::NoSidecar => g.hooks.no_sidecar.store(true, Ordering::SeqCst),
        Seam::FailRead => {
            *g.hooks.fail_read.lock().unwrap() = Some(Box::new(|p| {
                (p == "a.qmd").then_some(std::io::ErrorKind::PermissionDenied)
            }))
        }
        Seam::FailCatBlobs => g.hooks.fail_cat_blobs.store(true, Ordering::SeqCst),
        Seam::MissingBlob => {
            *g.hooks.missing_blob.lock().unwrap() = Some(Box::new(|p| p == "a.qmd"))
        }
        Seam::FailAttach => *g.hooks.fail_attach.lock().unwrap() = Some(Box::new(|p| p == "a.qmd")),
    }
}

fn uninstall(rig: &Rig, seam: Seam) {
    let g = rig.ctx.git_epochs().unwrap();
    match seam {
        Seam::NoSidecar => g.hooks.no_sidecar.store(false, Ordering::SeqCst),
        Seam::FailRead => *g.hooks.fail_read.lock().unwrap() = None,
        Seam::FailCatBlobs => g.hooks.fail_cat_blobs.store(false, Ordering::SeqCst),
        Seam::MissingBlob => *g.hooks.missing_blob.lock().unwrap() = None,
        Seam::FailAttach => *g.hooks.fail_attach.lock().unwrap() = None,
    }
}

/// Paths of `switch` that drop a file without merging it must not make the backstop request a decision every cycle:
/// the per-file latch lets the ordinary merge proceed once a decision has run for the same checkpoint.
#[tokio::test]
async fn a_decision_that_does_not_merge_the_file_is_not_requested_again() {
    for seam in [
        Seam::NoSidecar,
        Seam::FailRead,
        Seam::FailCatBlobs,
        Seam::MissingBlob,
        Seam::FailAttach,
    ] {
        let rig = two_files(DiskWritePolicy::WriteBack).await;
        dirty_synced(&rig).await;
        install(&rig, seam);
        std::fs::write(rig.dir.join("a.qmd"), A).unwrap();
        past_the_mtime_skip().await;
        // `FailRead` fails the ordinary sync's read too, so it only reaches the backstop through the decision.
        for _ in 0..3 {
            rig.ctx.sync_all().await;
            rig.settle().await;
        }
        let after_first = (requested(&rig), records(&rig));
        for _ in 0..10 {
            past_the_mtime_skip_short().await;
            rig.ctx.sync_all().await;
            rig.settle().await;
        }
        assert_eq!(
            (requested(&rig), records(&rig)),
            after_first,
            "{seam:?}: no loop"
        );
        assert!(requested(&rig) <= 1, "{seam:?}: at most one request");
        // A later edit by a collaborator still reaches the disk.
        if matches!(seam, Seam::FailRead) {
            // The read failed for the ordinary sync too, so the discard is first seen once the hook is gone.
            uninstall(&rig, seam);
            past_the_mtime_skip().await;
            rig.ctx.sync_all().await;
            rig.settle().await;
        }
        let d = rig.doc_id("a.qmd");
        rig.edit_doc(&d, "# A\n\ncollaborator\n").await;
        past_the_mtime_skip().await;
        rig.ctx.sync_all().await;
        assert_eq!(rig.read("a.qmd"), "# A\n\ncollaborator\n", "{seam:?}");
        if !matches!(seam, Seam::FailRead) {
            uninstall(&rig, seam);
        }
    }
}

/// Decision BF (F-131): a file whose attachment keeps an old blob while HEAD's moved is never merged by ordinary
/// sync, and the guard requests a decision once per HEAD blob.
#[tokio::test]
async fn a_stale_blob_file_is_not_merged_by_ordinary_sync() {
    for seam in [Seam::FailRead, Seam::FailAttach] {
        let rig = two_files(DiskWritePolicy::WriteBack).await;
        let d = rig.doc_id("a.qmd");
        make_other_branch(&rig, "# A other\n\nmain text\n");
        if matches!(seam, Seam::FailAttach) {
            // A canonical document must exist at the other blob for the attach to fail.
            rig.git(&["switch", "-q", "other"]);
            rig.settle().await;
            rig.git(&["switch", "-q", "main"]);
            rig.settle().await;
        } else {
            rig.settle().await;
        }
        install(&rig, seam);
        rig.git(&["switch", "-q", "other"]);
        rig.settle().await;
        if matches!(seam, Seam::FailRead) {
            uninstall(&rig, seam);
        }
        let disk_before = rig.read("a.qmd");
        let before = requested(&rig);
        past_the_mtime_skip().await;
        rig.ctx.sync_all().await;
        assert_eq!(rig.text("a.qmd").await, A, "{seam:?}: nothing merged");
        assert_eq!(rig.doc_id("a.qmd"), d, "{seam:?}");
        assert_eq!(rig.read("a.qmd"), disk_before, "{seam:?}: disk unchanged");
        assert_eq!(requested(&rig), before + 1, "{seam:?}: one request");
        for _ in 0..10 {
            rig.ctx.sync_all().await;
        }
        assert_eq!(requested(&rig), before + 1, "{seam:?}: the latch holds");
        assert_eq!(rig.text("a.qmd").await, A, "{seam:?}");
        // The next decision decides the file again: row 5.
        if matches!(seam, Seam::FailAttach) {
            uninstall(&rig, seam);
        }
        rig.settle().await;
        assert_eq!(row_of(&rig, "a.qmd"), "5", "{seam:?}");
    }
}

/// A file with no checkpoint yet (nothing synced it) never requests a decision.
#[tokio::test]
async fn a_file_with_no_checkpoint_never_requests_a_decision() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    rig.write("a.qmd", "# A\n\ndisk edit\n");
    rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .forget_checkpoint
        .lock()
        .unwrap()
        .push("a.qmd".into());
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    assert_eq!(requested(&rig), 0);
    assert_eq!(
        rig.text("a.qmd").await,
        "# A\n\ndisk edit\n",
        "an ordinary sync took the edit"
    );
}

/// Binary files participate: a restored `.png` records one `discarded`, merges the bytes, and advances the checkpoint.
#[tokio::test]
async fn restoring_a_tracked_binary_records_one_discard_and_merges_the_bytes() {
    let rig = Rig::new(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", A.as_bytes()), ("logo.png", &[1, 2, 3, 4, 5])],
    )
    .await;
    std::fs::write(rig.dir.join("logo.png"), [9, 9, 9]).unwrap();
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    let d = rig.doc_id("logo.png");
    let bytes_of = |h: samod::DocHandle| {
        h.with_document(|d| quarto_hub::resource::read_binary_content(d))
            .unwrap()
    };
    assert_eq!(
        bytes_of(rig.handle(&d).await),
        vec![9, 9, 9],
        "the edit synced into the document"
    );
    rig.git(&["restore", "logo.png"]);
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    rig.settle().await;
    assert_eq!(row_of(&rig, "logo.png"), "2");
    assert_eq!(discards(&rig), 1);
    assert_eq!(rig.doc_id("logo.png"), d);
    assert_eq!(
        bytes_of(rig.handle(&d).await),
        vec![1, 2, 3, 4, 5],
        "the restored bytes merged"
    );
    for _ in 0..3 {
        past_the_mtime_skip_short().await;
        rig.ctx.sync_all().await;
        rig.settle().await;
    }
    assert_eq!(
        discards(&rig),
        1,
        "the checkpoint advanced: no further decision"
    );
}

/// The merge happens inside the decision, in order: the `sync:<path>` event is logged, before the index change.
#[tokio::test]
async fn the_row_2_sync_happens_inside_the_decision() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    dirty_synced(&rig).await;
    let g = rig.ctx.git_epochs().unwrap();
    g.hooks.events.lock().unwrap().clear();
    rig.git(&["reset", "--hard"]);
    rig.settle().await;
    let events = g.hooks.events.lock().unwrap().clone();
    let sync = events
        .iter()
        .position(|e| e == "sync:a.qmd")
        .expect("a sync event");
    let index = events
        .iter()
        .position(|e| e == "index")
        .expect("an index event");
    assert!(sync < index, "{events:?}");
    assert_eq!(discards(&rig), 1);
    assert_eq!(rig.text("a.qmd").await, A);
}

/// The contract's accepted gap: a repository with no reflog logs one line at startup.
#[tokio::test]
async fn a_repository_without_a_reflog_logs_one_line_at_startup() {
    super::support::install_tracing_once();
    let mut rig = Rig::build(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", A.as_bytes())],
        GitTracking::Track,
        false,
    )
    .await;
    rig.git(&["config", "core.logAllRefUpdates", "false"]);
    rig.git(&["add", "-A"]);
    rig.git(&["commit", "-q", "-m", "init"]);
    assert!(
        !rig.dir.join(".git/logs/HEAD").exists(),
        "the repository keeps no reflog"
    );
    rig.restart().await;
    let lines = super::support::snapshot_events()
        .into_iter()
        .filter(|e| {
            e.fields
                .get("message")
                .is_some_and(|m| m.contains("keeps no reflog"))
        })
        .count();
    assert_eq!(lines, 1, "one startup line");
}

// ---------------------------------------------------------------- GS-6a-3: row 5 arrives through arrival_case

use super::support::{DocKind, foreign_doc, unreachable_binary_doc_id};

fn register(rig: &Rig, path: &str, blob: &str, doc: &str, generation: i64) {
    let ops = vec![RegistryOp::Put {
        key: registry::registry_key(path, blob, doc).unwrap(),
        generation,
    }];
    rig.sidecar().with_document(|d| {
        d.transact::<_, _, automerge::AutomergeError>(|tx| {
            regdoc::apply_in(tx, &ops);
            Ok(())
        })
        .unwrap();
    });
}

/// Builds, from one hub row of `arrival-cases.json`, a repository and a hub that decide to arrive at `path` when
/// the test switches to branch `other`. `None` (with the reason in the skip list) for a row the hub cannot reach.
async fn arrival_rig_for(row: &serde_json::Value) -> Option<(Rig, String)> {
    let binary = row["kind"] == "binary";
    let policy = match row["policy"].as_str() {
        Some("ReadOnly") => DiskWritePolicy::ReadOnly,
        _ => DiskWritePolicy::WriteBack,
    };
    let attached = row["attached"].as_str().unwrap_or("none");
    let bytes = |s: &str| -> Vec<u8> {
        if binary {
            format!("bin:{s}").into_bytes()
        } else {
            format!("# {s}\n").into_bytes()
        }
    };
    let path = match (binary, attached) {
        (false, "none") => "n.qmd",
        (false, _) => "a.qmd",
        (true, "none") => "n.png",
        (true, _) => "a.png",
    };
    let doc_kind = if binary {
        DocKind::Binary
    } else {
        DocKind::Text
    };
    let mut files: Vec<(&str, Vec<u8>)> = vec![("keep.qmd", b"# keep\n".to_vec())];
    if attached != "none" {
        files.push((path, bytes("main")));
    }
    let files_ref: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (*p, b.as_slice())).collect();
    let rig = Rig::new(policy, &files_ref).await;
    rig.git(&["switch", "-q", "-c", "other"]);
    let disk = bytes(row["disk"].as_str().unwrap());
    std::fs::write(rig.dir.join(path), &disk).unwrap();
    rig.git(&["add", "-A"]);
    rig.git(&["commit", "-qm", "other"]);
    rig.git(&["switch", "-q", "main"]);
    let blob = rig.blob_of("other", path);

    let canonical_id: Option<String> = if row.get("doc").is_some_and(|d| !d.is_null()) {
        let content = bytes(row["doc"].as_str().unwrap());
        let id = if row["canonicalUnavailable"] == true {
            rig.ctx
                .git_epochs()
                .unwrap()
                .hooks
                .attach_timeout_ms
                .store(50, Ordering::SeqCst);
            if binary {
                unreachable_binary_doc_id(&content).await
            } else {
                unreachable_doc_id(std::str::from_utf8(&content).unwrap()).await
            }
        } else if attached == "canonical" {
            let id = rig.doc_id(path);
            if !binary {
                rig.edit_doc(&id, std::str::from_utf8(&content).unwrap())
                    .await;
            }
            id
        } else {
            foreign_doc(rig.ctx.repo(), doc_kind, &content)
                .await
                .document_id()
                .to_string()
        };
        register(&rig, path, &blob, &id, 5);
        Some(id)
    } else {
        None
    };
    match attached {
        "other" => {
            let third = foreign_doc(rig.ctx.repo(), doc_kind, &bytes("third"))
                .await
                .document_id()
                .to_string();
            rig.ctx.index().add_file(path, &third).unwrap();
        }
        "canonical" if canonical_id.is_none() => return None, // a canonical attachment needs a document
        _ => {}
    }
    if row["liveUnderOtherPath"] == true {
        let id = canonical_id.as_ref()?;
        rig.ctx.index().add_file("c.qmd", id).unwrap();
    }
    if row["caseCollision"] == true {
        let twin = foreign_doc(rig.ctx.repo(), doc_kind, &bytes("twin"))
            .await
            .document_id()
            .to_string();
        register(&rig, &path.to_uppercase(), &blob, &twin, 1);
    }
    Some((rig, path.to_string()))
}

fn arrival_rows() -> Vec<serde_json::Value> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ts-packages/quarto-git-epochs/fixtures/decision-tables/arrival-cases.json");
    let all: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    all.into_iter().filter(|r| r["peer"] == "hub").collect()
}

#[tokio::test]
async fn the_hubs_rows_of_arrival_cases_json_arrive_through_arrival_case() {
    let rows = arrival_rows();
    assert!(!rows.is_empty());
    for row in rows {
        let id = row["id"].as_str().unwrap().to_string();
        let Some((rig, path)) = arrival_rig_for(&row).await else {
            panic!("{id}: the hub cannot reach this row; list it in the skip list with the reason");
        };
        let canonical = rig
            .view()
            .entries
            .iter()
            .find(|e| e.path == path)
            .map(|e| e.doc.clone());
        rig.git(&["switch", "-q", "other"]);
        rig.settle().await;
        let ex = &row["expected"];
        let action = ex["action"].as_str().unwrap();
        let doc = rig.doc_id(&path);
        let (att_doc, att_blob, att_gen) = rig
            .ctx
            .git_epochs()
            .unwrap()
            .attachment(&path)
            .unwrap_or_else(|| panic!("{id}: no attachment"));
        let blob = rig.blob_of("other", &path);
        assert_eq!(att_doc, doc, "{id}: the attachment follows the index");
        assert_eq!(att_blob, blob, "{id}");
        let st = rig.ctx.git_status();
        let recorded: Vec<&str> = st
            .decisions
            .iter()
            .filter(|d| d.files.contains(&path))
            .map(|d| d.kind.as_str())
            .collect();
        match ex.get("event").and_then(|e| e.as_str()) {
            Some(ev) => assert!(recorded.contains(&ev), "{id}: event {ev} in {recorded:?}"),
            None => assert!(recorded.is_empty(), "{id}: no event, got {recorded:?}"),
        }
        let registered: Vec<_> = rig.entry_for(&path, &blob);
        match action {
            "create-from-disk" => {
                assert!(registered.iter().any(|e| e.doc == doc), "{id}: registered");
                assert_eq!(
                    att_gen,
                    Some(registered.iter().map(|e| e.generation).max().unwrap())
                );
            }
            "create-from-disk-unregistered" => {
                assert_ne!(Some(&doc), canonical.as_ref(), "{id}: a new document");
                assert!(
                    !registered.iter().any(|e| e.doc == doc),
                    "{id}: unregistered"
                );
                assert_eq!(att_gen, None, "{id}");
            }
            "attach-silently" => {
                assert_eq!(Some(&doc), canonical.as_ref(), "{id}");
                assert_eq!(att_gen, Some(5), "{id}");
            }
            "join-and-warn" => {
                assert_eq!(Some(&doc), canonical.as_ref(), "{id}");
                assert_eq!(
                    rig.read(&path),
                    rig.text(&path).await,
                    "{id}: doc text written to disk"
                );
            }
            other => panic!("{id}: the test has no assertion for action {other}"),
        }
        if !path.ends_with(".png") {
            let want_disk =
                if action == "create-from-disk-unregistered" || action == "create-from-disk" {
                    rig.text(&path).await
                } else {
                    rig.read(&path)
                };
            assert_eq!(rig.text(&path).await, want_disk, "{id}");
        }
    }
}

#[tokio::test]
async fn row_5_forks_a_document_live_under_another_path_and_registers_the_fork() {
    let row = serde_json::json!({"id":"fork","peer":"hub","role":"owner","policy":"WriteBack","kind":"text",
        "disk":"T","doc":"T","attached":"none","liveUnderOtherPath":true});
    let (rig, path) = arrival_rig_for(&row).await.unwrap();
    let canonical = rig
        .view()
        .entries
        .iter()
        .find(|e| e.path == path)
        .unwrap()
        .doc
        .clone();
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    let doc = rig.doc_id(&path);
    assert_ne!(doc, canonical, "forked");
    assert_eq!(rig.doc_id("c.qmd"), canonical);
    let blob = rig.blob_of("other", &path);
    let reg = rig.entry_for(&path, &blob);
    assert!(
        reg.iter().any(|e| e.doc == doc && e.generation == 6),
        "{reg:?}"
    );
    let att = rig.ctx.git_epochs().unwrap().attachment(&path).unwrap();
    assert_eq!(att.2, Some(6));
}

#[tokio::test]
async fn row_5_with_a_case_collision_is_ordinary_sync_and_keeps_the_old_attachment() {
    let row = serde_json::json!({"id":"collision","peer":"hub","role":"owner","policy":"WriteBack","kind":"text",
        "disk":"T","doc":"T","attached":"canonical","caseCollision":true});
    let (rig, path) = arrival_rig_for(&row).await.unwrap();
    let before = rig.doc_id(&path);
    let old_blob = rig.blob_of("main", &path);
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    assert_eq!(rig.doc_id(&path), before, "no flip");
    let att = rig.ctx.git_epochs().unwrap().attachment(&path).unwrap();
    assert_eq!(att.1, old_blob, "the attachment keeps its old blob");
    assert!(
        !rig.ctx
            .git_status()
            .decisions
            .iter()
            .any(|d| d.files.contains(&path)),
        "no event"
    );
}

/// Writes `text` into `rel` from the `before_arrival_write` hook, once.
fn write_from_hook(rig: &Rig, rel: &'static str, text: &'static str) {
    let abs = rig.dir.join(rel);
    *rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .before_arrival_write
        .lock()
        .unwrap() = Some(Box::new(move |p| {
        if p == rel {
            std::fs::write(&abs, text).unwrap();
        }
    }));
}

#[tokio::test]
async fn an_edit_between_the_decision_and_the_arrival_write_is_never_overwritten() {
    // (doc present, doc text): create (no doc), attach (doc equals the disk), join (doc differs).
    for (label, doc) in [("create", None), ("attach", Some("T")), ("join", Some("B"))] {
        let mut row = serde_json::json!({"id":label,"peer":"hub","role":"owner","policy":"WriteBack",
            "kind":"text","disk":"T","attached":"none"});
        if let Some(d) = doc {
            row["doc"] = serde_json::json!(d);
        }
        let (rig, path) = arrival_rig_for(&row).await.unwrap();
        // The row's disk text is "# T\n"; the hook rewrites the file after the decision measured it.
        write_from_hook(&rig, "n.qmd", "# new text\n");
        let canonical = rig
            .view()
            .entries
            .iter()
            .find(|e| e.path == path)
            .map(|e| e.doc.clone());
        rig.git(&["switch", "-q", "other"]);
        rig.settle().await;
        assert_eq!(
            rig.read(&path),
            "# new text\n",
            "{label}: the new text survives"
        );
        let doc_id = rig.doc_id(&path);
        assert_ne!(
            Some(&doc_id),
            canonical.as_ref(),
            "{label}: a new document, not the canonical one"
        );
        assert_eq!(
            rig.text(&path).await,
            "# new text\n",
            "{label}: created from the new text"
        );
        let blob = rig.blob_of("other", &path);
        assert!(
            !rig.entry_for(&path, &blob).iter().any(|e| e.doc == doc_id),
            "{label}: unregistered"
        );
        let st = rig.ctx.git_status();
        assert!(
            st.decisions
                .iter()
                .any(|d| d.kind == "seeded" && d.files.contains(&path)),
            "{label}: {:?}",
            st.decisions
        );
        // The checkpoint pairs the new heads with the new text: a later sync merges nothing and keeps the text.
        rig.ctx.sync_all().await;
        assert_eq!(rig.text(&path).await, "# new text\n", "{label}");
        assert_eq!(rig.read(&path), "# new text\n", "{label}");
    }
}

// ---------------------------------------------------------------- GS-6b-1: relabel rows 3 and 4

const EDIT: &str = "# A\n\nmain text\n\nedit\n";

/// Edits `a.qmd`, syncs the edit, and commits it; `settle` relabels (row 3: a plain commit).
async fn commit_synced_edit(rig: &Rig) {
    rig.write("a.qmd", EDIT);
    rig.ctx.sync_all().await;
    rig.git(&["commit", "-qam", "edit a"]);
    rig.settle().await;
}

/// R4 (pinning test: passes after GS-6a-1, failed before the epic): `reset --soft` relabels, no new document.
#[tokio::test]
async fn reset_soft_relabels_and_makes_no_new_doc() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let id = rig.doc_id("a.qmd");
    commit_synced_edit(&rig).await;
    rig.git(&["reset", "--soft", "HEAD~1"]);
    rig.settle().await;
    assert_eq!(row_of(&rig, "a.qmd"), "4");
    assert_eq!(rig.doc_id("a.qmd"), id, "no flip");
    assert_eq!(rig.read("a.qmd"), EDIT);
    let old = rig.blob_of("HEAD", "a.qmd");
    assert!(rig.entry_for("a.qmd", &old).iter().any(|e| e.doc == id));
}

/// Decision N, dirty disk (pinning test): the undone commit's text on disk is never overwritten.
#[tokio::test]
async fn reset_mixed_over_a_canonical_elsewhere_keeps_the_dirty_disk() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let id = rig.doc_id("a.qmd");
    let b0 = rig.blob_of("HEAD", "a.qmd");
    commit_synced_edit(&rig).await;
    let foreign = foreign_doc(rig.ctx.repo(), DocKind::Text, A.as_bytes()).await;
    register(&rig, "a.qmd", &b0, &foreign.document_id().to_string(), 0);
    rig.git(&["reset", "--mixed", "HEAD~1"]);
    rig.settle().await;
    assert_eq!(rig.read("a.qmd"), EDIT, "the disk text survives");
    assert_eq!(rig.doc_id("a.qmd"), id, "the owner keeps its document");
    assert!(
        !rig.ctx
            .git_status()
            .decisions
            .iter()
            .any(|d| d.kind == "joined"),
        "no Join"
    );
}

/// Decision N, clean disk: disk, checkpoint and the new blob agree, no reflog entry makes it row 4, and another
/// document is canonical at the new blob, so the owner arrives.
#[tokio::test]
async fn row_4_with_a_clean_disk_arrives_at_the_canonical_document() {
    let mut rig = Rig::build(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", A.as_bytes())],
        GitTracking::Track,
        false,
    )
    .await;
    rig.git(&["config", "core.logAllRefUpdates", "false"]);
    rig.git(&["add", "-A"]);
    rig.git(&["commit", "-q", "-m", "init"]);
    rig.restart().await;
    let own = rig.doc_id("a.qmd");
    rig.write("a.qmd", EDIT);
    rig.ctx.sync_all().await;
    let b1 = blob_id(EDIT.as_bytes());
    let foreign = foreign_doc(rig.ctx.repo(), DocKind::Text, EDIT.as_bytes()).await;
    let fid = foreign.document_id().to_string();
    register(&rig, "a.qmd", &b1, &fid, 0);
    rig.git(&["commit", "-qam", "edit a"]);
    assert!(
        rig.ctx.git_status().pending,
        "pending before the first tick"
    );
    rig.settle().await;
    assert_eq!(row_of(&rig, "a.qmd"), "4");
    assert_ne!(own, fid);
    assert_eq!(rig.doc_id("a.qmd"), fid, "arrived at the canonical doc");
}

/// The relabeled document's own key at the new blob does not displace it: its generation stays.
#[tokio::test]
async fn a_repeated_relabel_keeps_the_generation() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let id = rig.doc_id("a.qmd");
    let b0 = rig.blob_of("HEAD", "a.qmd");
    let b1 = blob_id(EDIT.as_bytes());
    // The registry write of a relabel landed (the document already holds (a, b1)) before the attachment moved.
    register(&rig, "a.qmd", &b1, &id, 0);
    commit_synced_edit(&rig).await;
    let at_new = rig.entry_for("a.qmd", &b1);
    assert_eq!(at_new.len(), 1, "{at_new:?}");
    assert_eq!(at_new[0].generation, 0, "the generation did not jump");
    assert!(rig.entry_for("a.qmd", &b0).is_empty());
}

/// Row 3 syncs the file before it relabels it (contract table).
#[tokio::test]
async fn row_3_syncs_before_it_relabels() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let g = rig.ctx.git_epochs().unwrap();
    g.hooks.events.lock().unwrap().clear();
    rig.write("a.qmd", EDIT);
    rig.git(&["commit", "-qam", "edit a"]);
    assert!(
        !rig.text("a.qmd").await.contains("edit"),
        "the doc lacks the edit before the decision"
    );
    rig.settle().await;
    assert_eq!(row_of(&rig, "a.qmd"), "3");
    assert_eq!(rig.text("a.qmd").await, EDIT);
    let events = g.hooks.events.lock().unwrap().clone();
    let sync = events.iter().position(|e| e == "sync:a.qmd").expect("sync");
    let registry = events
        .iter()
        .position(|e| e == "registry")
        .expect("registry");
    assert!(sync < registry, "{events:?}");
    rig.git(&["switch", "-q", "--detach", "HEAD~1"]);
    rig.settle().await;
    rig.git(&["switch", "-q", "main"]);
    rig.settle().await;
    assert_eq!(rig.read("a.qmd"), EDIT);
    assert_eq!(rig.text("a.qmd").await, EDIT);
}

/// Decision AD, hub effect: the attachment takes the generation the relabel registered.
#[tokio::test]
async fn the_attachment_takes_the_generation_the_relabel_registered() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let id = rig.doc_id("a.qmd");
    let b1 = blob_id(EDIT.as_bytes());
    // Another document is already established at the blob the commit lands on (the squash case).
    let other = foreign_doc(rig.ctx.repo(), DocKind::Text, EDIT.as_bytes()).await;
    register(&rig, "a.qmd", &b1, &other.document_id().to_string(), 0);
    // The hub processes the foreign change first (it concerns no attached blob yet); the commit then relabels.
    rig.settle().await;
    commit_synced_edit(&rig).await;
    let g = rig.ctx.git_epochs().unwrap();
    let (doc, blob, generation) = g.attachment("a.qmd").unwrap();
    assert_eq!(doc, id);
    assert_eq!(blob, b1);
    assert_eq!(generation, Some(1), "max + 1");
    let mine = rig
        .entry_for("a.qmd", &b1)
        .into_iter()
        .find(|e| e.doc == id)
        .unwrap();
    assert_eq!(mine.generation, 1);
}

/// A row 6 document (no registry entry) gets its first generation at the commit that relabels it.
#[tokio::test]
async fn a_row_6_document_gets_a_generation_at_its_first_commit() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    rig.write("a.qmd", "# A\n\nunregistered\n");
    rig.git(&["switch", "-q", "-c", "side"]);
    rig.git(&["commit", "-qam", "side"]);
    rig.settle().await;
    let g = rig.ctx.git_epochs().unwrap();
    let (_, blob, generation) = g.attachment("a.qmd").unwrap();
    assert_eq!(blob, rig.blob_of("HEAD", "a.qmd"));
    assert!(generation.is_some(), "{generation:?}");
}

// ---------------------------------------------------------------- GS-6b-2: line endings, the absent disk, sparse checkout

/// RF6 (decision K): a CRLF rewrite of a clean, unedited file under `core.autocrlf=true` is the blob and the
/// checkpoint, not a discard. Fails before the fold: the raw hash of the CRLF disk differs from the LF checkpoint.
#[tokio::test]
async fn a_crlf_rewrite_of_a_clean_file_is_not_a_discard() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    rig.git(&["config", "core.autocrlf", "true"]);
    // `checkout-index -f` leaves an up-to-date file alone (git 2.55), so remove it first; the rewrite then comes from
    // the index with CRLF endings and refreshes the index stat.
    std::fs::remove_file(rig.dir.join("a.qmd")).unwrap();
    rig.git(&["checkout-index", "-f", "-u", "--", "a.qmd"]);
    assert!(
        std::fs::read(rig.dir.join("a.qmd"))
            .unwrap()
            .windows(2)
            .any(|w| w == b"\r\n"),
        "the rewrite left CRLF line endings"
    );
    // `skip_file` skips a file under 500 ms old within 2 s of the gate closing; wait it out so the backstop runs.
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    rig.settle().await;
    assert_eq!(requested(&rig), 0, "no decision for an unedited file");
    assert_eq!(discards(&rig), 0, "no discarded record");
}

/// Decision W: the ordinary sync still compares the raw hash, so a line-ending-only edit is an ordinary edit.
/// Nothing in the hub folds line endings except `disk_eq_synced` and `disk_is_blob`. Pinning.
#[tokio::test]
async fn a_line_ending_only_edit_is_an_ordinary_edit_never_a_discard() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    rig.write("a.qmd", "# A\r\n\r\nmain text\r\n");
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    rig.settle().await;
    assert_eq!(discards(&rig), 0);
    assert_eq!(rig.text("a.qmd").await, "# A\r\n\r\nmain text\r\n");
}

/// Pinning: an absent working copy is neither an edit nor a deletion (decision J, RF5).
#[tokio::test]
async fn an_absent_working_copy_changes_neither_the_document_nor_the_attachment() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = rig.doc_id("a.qmd");
    std::fs::remove_file(rig.dir.join("a.qmd")).unwrap();
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    rig.settle().await;
    assert_eq!(rig.doc_id("a.qmd"), d);
    assert_eq!(rig.text("a.qmd").await, A);
    assert!(rig.ctx.index().has_file("a.qmd"), "still listed");
    assert_eq!(records(&rig), 0, "nothing recorded");
    assert_eq!(requested(&rig), 0);
}

/// Decision AU, pinning: a blob that changes while the file is absent gives row 5 on the file's return.
#[tokio::test]
async fn a_blob_that_changes_while_the_file_is_absent_is_row_5_on_return() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    make_other_branch(&rig, "# A\n\nother text\n");
    rig.git(&["sparse-checkout", "set", "--no-cone", "b.qmd"]);
    assert!(!rig.dir.join("a.qmd").exists(), "a.qmd left the disk");
    rig.settle().await;
    rig.git(&["switch", "-q", "other"]);
    assert!(!rig.dir.join("a.qmd").exists(), "still absent on other");
    rig.settle().await;
    rig.git(&["sparse-checkout", "disable"]);
    assert_eq!(rig.read("a.qmd"), "# A\n\nother text\n");
    rig.settle().await;
    assert_eq!(row_of(&rig, "a.qmd"), "5");
    assert_eq!(discards(&rig), 0);
}

/// Decision S, F-2, pinning: deleting a file (skip-worktree or not) changes neither the document nor the pointer,
/// and a clean synced file that a sparse-checkout round trip returns is not a candidate.
#[tokio::test]
async fn skip_worktree_and_sparse_checkout_keep_documents_and_pointers() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let (da, db) = (rig.doc_id("a.qmd"), rig.doc_id("b.qmd"));
    rig.git(&["update-index", "--skip-worktree", "a.qmd"]);
    std::fs::remove_file(rig.dir.join("a.qmd")).unwrap();
    std::fs::remove_file(rig.dir.join("b.qmd")).unwrap();
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    rig.settle().await;
    assert_eq!(
        (rig.doc_id("a.qmd"), rig.doc_id("b.qmd")),
        (da.clone(), db.clone())
    );
    assert_eq!(
        (rig.text("a.qmd").await, rig.text("b.qmd").await),
        (A.into(), B.into())
    );
    rig.git(&["update-index", "--no-skip-worktree", "a.qmd"]);
    rig.git(&["checkout", "--", "a.qmd", "b.qmd"]);
    rig.settle().await;

    rig.git(&["sparse-checkout", "set", "--no-cone", "b.qmd"]);
    assert!(!rig.dir.join("a.qmd").exists());
    rig.settle().await;
    assert!(!rig.dir.join("a.qmd").exists(), "stays absent while set");
    assert_eq!(rig.doc_id("a.qmd"), da);
    rig.git(&["sparse-checkout", "disable"]);
    past_the_mtime_skip().await;
    rig.settle().await;
    rig.ctx.sync_all().await;
    rig.settle().await;
    assert_eq!(rig.doc_id("a.qmd"), da);
    assert_eq!(rig.read("a.qmd"), A);
    assert_eq!(discards(&rig), 0, "a clean file returns without a discard");
    assert_eq!(requested(&rig), 0, "no decision for it");
}

// ---------------------------------------------------------------- GS-7: re-evaluation and repair read the attachment

fn apply(rig: &Rig, ops: Vec<RegistryOp>) {
    rig.sidecar().with_document(|d| {
        d.transact::<_, _, automerge::AutomergeError>(|tx| {
            regdoc::apply_in(tx, &ops);
            Ok(())
        })
        .unwrap();
    });
}

/// Another peer's relabel of `doc` at `path` from `from` to `to` (decision AD: one change).
fn peer_relabel(rig: &Rig, path: &str, from: &str, to: &str, doc: &str, generation: i64) {
    apply(
        rig,
        vec![
            RegistryOp::Put {
                key: registry::registry_key(path, to, doc).unwrap(),
                generation,
            },
            RegistryOp::Delete {
                key: registry::registry_key(path, from, doc).unwrap(),
            },
        ],
    );
}

/// A foreign text document whose id sorts below `below` (the tie between two documents breaks on the id).
async fn foreign_doc_below(rig: &Rig, below: &str, text: &str) -> String {
    loop {
        let h = foreign_doc(rig.ctx.repo(), DocKind::Text, text.as_bytes()).await;
        let id = h.document_id().to_string();
        if id.as_str() < below {
            return id;
        }
    }
}

/// The decision records, as `(kind, row, files)`.
fn record_list(rig: &Rig) -> Vec<(String, String, Vec<String>)> {
    rig.ctx
        .git_status()
        .decisions
        .into_iter()
        .map(|d| (d.kind, d.row, d.files))
        .collect()
}

/// V2 (ported from the repro patch, by hand): after a row 6 seeded document, an unrelated commit and an unrelated
/// sidecar change must not re-seed and re-flip the dirty file. Fails before GS-7: `reevaluate` re-runs arrival for
/// every attached document that is not canonical, and a row 6 document is never registered.
#[tokio::test]
async fn an_unrelated_sidecar_change_does_not_reseed_a_row_6_document() {
    let main_text = "t1\n\nmid\n\nbottom\n";
    let other_text = "T1\n\nmid\n\nbottom\n";
    let rig = Rig::new(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", main_text.as_bytes()), ("b.qmd", B.as_bytes())],
    )
    .await;
    rig.git(&["switch", "-q", "-c", "other"]);
    rig.write("a.qmd", other_text);
    rig.git(&["commit", "-qam", "other"]);
    rig.settle().await;
    rig.git(&["switch", "-q", "main"]);
    rig.settle().await;
    rig.write("a.qmd", "t1\n\nmid\n\nbottom edited\n");
    rig.git(&["switch", "-q", "-m", "other"]);
    rig.settle().await;
    rig.ctx.sync_all().await;
    let mut ids = vec![rig.doc_id("a.qmd")];

    // An unrelated commit of b.qmd while a.qmd stays dirty.
    rig.write("b.qmd", "# B\n\nedited b\n");
    rig.ctx.sync_all().await;
    rig.git(&["add", "b.qmd"]);
    rig.git(&["commit", "-qm", "edit b"]);
    rig.settle().await;
    rig.settle().await;
    ids.push(rig.doc_id("a.qmd"));

    // A peer changes the sidecar for the unrelated file, so `reevaluate` runs.
    let b_blob = rig.blob_of("HEAD", "b.qmd");
    let b_doc = rig.doc_id("b.qmd");
    apply(
        &rig,
        vec![RegistryOp::Put {
            key: registry::registry_key("b.qmd", &b_blob, &b_doc).unwrap(),
            generation: 99,
        }],
    );
    rig.settle().await;
    rig.settle().await;
    ids.push(rig.doc_id("a.qmd"));
    let distinct: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!(distinct.len(), 1, "a.qmd flipped; ids in order: {ids:?}");
    let g = rig.ctx.git_epochs().unwrap();
    assert_eq!(
        g.attachment("a.qmd").unwrap().2,
        None,
        "a row 6 document stays unregistered"
    );
}

/// RF4: another peer's relabel removes `(a.qmd, B0, D)` while the hub is attached to D at B0 and HEAD is still B0.
/// The hub registers the key again. Two cases: a document the hub arrived at, and one it registered at startup.
#[tokio::test]
async fn a_peers_relabel_away_from_the_attached_blob_is_repaired() {
    for startup in [false, true] {
        let mut rig = two_files(DiskWritePolicy::WriteBack).await;
        if startup {
            // Startup finds the key present and plans nothing; the attachment still takes its generation.
            rig.restart().await;
        } else {
            make_other_branch(&rig, "# A\n\nother\n");
            rig.git(&["switch", "-q", "other"]);
            rig.settle().await;
        }
        let g = rig.ctx.git_epochs().unwrap();
        let (doc, b0, generation) = g.attachment("a.qmd").unwrap();
        let generation = generation.expect("registered");
        assert_eq!(b0, rig.blob_of("HEAD", "a.qmd"), "startup={startup}");
        assert_eq!(rig.entry_for("a.qmd", &b0).len(), 1);

        let b1 = blob_id(b"# A\n\nsome other blob\n");
        peer_relabel(&rig, "a.qmd", &b0, &b1, &doc, generation);
        assert!(rig.entry_for("a.qmd", &b0).is_empty());
        rig.settle().await;
        let again = rig.entry_for("a.qmd", &b0);
        assert_eq!(again.len(), 1, "startup={startup}: registered again");
        assert_eq!(again[0].doc, doc);
        assert_eq!(
            again[0].generation, generation,
            "at the attachment's own generation"
        );
        assert_eq!(rig.doc_id("a.qmd"), doc, "no flip");
    }
}

/// Decision P: the repair stops once the hub has moved on, and the hub's own relabel is not undone.
#[tokio::test]
async fn the_repair_stops_once_the_hub_has_moved_on() {
    // (1) The hub's HEAD blob for the path is no longer the attached blob: the last decision skipped the file.
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let g = rig.ctx.git_epochs().unwrap();
    let (doc, b0, generation) = g.attachment("a.qmd").unwrap();
    *g.hooks.fail_read.lock().unwrap() = Some(Box::new(|p| {
        (p == "a.qmd").then_some(std::io::ErrorKind::PermissionDenied)
    }));
    rig.write("a.qmd", EDIT);
    rig.git(&["commit", "-qam", "edit a"]);
    rig.settle().await;
    *g.hooks.fail_read.lock().unwrap() = None;
    assert_eq!(
        g.attachment("a.qmd").unwrap().1,
        b0,
        "the skipped file keeps its blob"
    );
    let b1 = blob_id(EDIT.as_bytes());
    peer_relabel(&rig, "a.qmd", &b0, &b1, &doc, generation.unwrap());
    // A sidecar change reaches `reevaluate` with the gate open and no decision for the file.
    rig.settle().await;
    assert!(
        rig.entry_for("a.qmd", &b0).is_empty(),
        "the peer's relabel is not undone: {:?}",
        rig.view().entries
    );

    // (2) The hub's own relabel at a commit does not re-add the key it removed.
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let b0 = rig.blob_of("HEAD", "a.qmd");
    commit_synced_edit(&rig).await;
    assert!(rig.entry_for("a.qmd", &b0).is_empty());
    let b_blob = rig.blob_of("HEAD", "b.qmd");
    let foreign = foreign_doc(rig.ctx.repo(), DocKind::Text, B.as_bytes()).await;
    register(
        &rig,
        "b.qmd",
        &b_blob,
        &foreign.document_id().to_string(),
        9,
    );
    rig.settle().await;
    rig.settle().await;
    assert!(
        rig.entry_for("a.qmd", &b0).is_empty(),
        "the key the hub removed stays removed"
    );
}

/// The attachment's lifecycle (contract, registry operations): arrival sets the blob and the generation registered
/// or joined; a relabel moves both; a row 6 document and a `ReadOnly` created document have no generation; a file
/// git removed has no attachment.
#[tokio::test]
async fn the_attachment_follows_the_lifecycle_table() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let g = rig.ctx.git_epochs().unwrap();
    let a0 = rig.blob_of("HEAD", "a.qmd");
    // Startup: the registered document at its blob and generation.
    let (d0, blob, gen0) = g.attachment("a.qmd").unwrap();
    assert_eq!((blob, gen0), (a0.clone(), Some(0)));

    // Arrival (Create): the blob arrived at, the generation registered.
    make_other_branch(&rig, "# A\n\nother\n");
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    let (d1, blob, gen1) = g.attachment("a.qmd").unwrap();
    assert_ne!(d1, d0);
    assert_eq!(blob, rig.blob_of("HEAD", "a.qmd"));
    assert_eq!(gen1, Some(1));

    // Arrival (Attach): the canonical document's generation.
    rig.git(&["switch", "-q", "main"]);
    rig.settle().await;
    assert_eq!(
        g.attachment("a.qmd"),
        Some((d0.clone(), a0.clone(), Some(0)))
    );

    // A relabel moves both.
    commit_synced_edit(&rig).await;
    let (d, blob, generation) = g.attachment("a.qmd").unwrap();
    assert_eq!((d, blob), (d0.clone(), blob_id(EDIT.as_bytes())));
    assert_eq!(generation, Some(0));

    // A row 6 document has no generation (the V2 setup: a dirty file carried across a checkout).
    let six = Rig::new(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", "t1\n\nmid\n\nbottom\n".as_bytes())],
    )
    .await;
    six.git(&["switch", "-q", "-c", "other"]);
    six.write("a.qmd", "T1\n\nmid\n\nbottom\n");
    six.git(&["commit", "-qam", "other"]);
    six.settle().await;
    six.git(&["switch", "-q", "main"]);
    six.settle().await;
    six.write("a.qmd", "t1\n\nmid\n\nbottom edited\n");
    six.git(&["switch", "-q", "-m", "other"]);
    six.settle().await;
    assert_eq!(
        six.ctx.git_epochs().unwrap().attachment("a.qmd").unwrap().2,
        None
    );

    // A file git removed has no attachment.
    rig.git(&["rm", "-q", "-f", "b.qmd"]);
    rig.git(&["commit", "-qm", "rm b"]);
    rig.settle().await;
    assert_eq!(g.attachment("b.qmd"), None);

    // A `ReadOnly` created document has no generation.
    let ro = two_files(DiskWritePolicy::ReadOnly).await;
    make_other_branch(&ro, "# A\n\nother\n");
    ro.git(&["switch", "-q", "other"]);
    ro.settle().await;
    let g = ro.ctx.git_epochs().unwrap();
    assert_eq!(g.attachment("a.qmd").unwrap().2, None);
}

/// The race, the end state that does not depend on which document wins. Two creators for one version, the hub's
/// file dirty after it registered: the hub's document text, its disk text, and its pointer are unchanged.
#[tokio::test]
async fn a_dirty_owner_keeps_its_document_and_text_whichever_document_wins() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = rig.doc_id("a.qmd");
    let b0 = rig.blob_of("HEAD", "a.qmd");
    let dirty = "# A\n\nmain text\n\nunsaved work\n";
    rig.write("a.qmd", dirty);
    rig.ctx.sync_all().await;
    let before = record_list(&rig);
    let foreign = foreign_doc(rig.ctx.repo(), DocKind::Text, A.as_bytes()).await;
    let gen_hub = rig.entry_for("a.qmd", &b0)[0].generation;
    register(
        &rig,
        "a.qmd",
        &b0,
        &foreign.document_id().to_string(),
        gen_hub,
    );
    rig.settle().await;
    assert_eq!(rig.doc_id("a.qmd"), d, "no flip");
    assert_eq!(rig.read("a.qmd"), dirty);
    assert_eq!(rig.text("a.qmd").await, dirty);
    assert_eq!(record_list(&rig), before, "no flip is recorded");
}

/// The race, the part that depends on the winner: the foreign document sorts below the hub's.
#[tokio::test]
async fn a_dirty_owner_that_loses_the_tie_keeps_its_document_and_a_clean_file_attaches_to_the_winner()
 {
    // A dirty owner.
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = rig.doc_id("a.qmd");
    let b0 = rig.blob_of("HEAD", "a.qmd");
    let dirty = "# A\n\nmain text\n\nunsaved work\n";
    rig.write("a.qmd", dirty);
    rig.ctx.sync_all().await;
    let before = record_list(&rig);
    let winner = foreign_doc_below(&rig, &d, A).await;
    let gen_hub = rig.entry_for("a.qmd", &b0)[0].generation;
    register(&rig, "a.qmd", &b0, &winner, gen_hub);
    let canon = registry::canonical(&rig.view(), "a.qmd", &b0)
        .unwrap()
        .doc
        .clone();
    assert_eq!(canon, winner, "the hub's document is no longer canonical");
    rig.settle().await;
    assert_eq!(rig.doc_id("a.qmd"), d, "the owner keeps its document");
    assert_eq!(rig.read("a.qmd"), dirty);
    assert_eq!(rig.text("a.qmd").await, dirty);
    // A second and third foreign sidecar change re-run nothing (V2).
    for gen_n in [5, 6] {
        let other = foreign_doc(rig.ctx.repo(), DocKind::Text, B.as_bytes()).await;
        let bb = rig.blob_of("HEAD", "b.qmd");
        register(&rig, "b.qmd", &bb, &other.document_id().to_string(), gen_n);
        rig.settle().await;
        assert_eq!(rig.doc_id("a.qmd"), d, "gen {gen_n}");
        assert_eq!(rig.text("a.qmd").await, dirty);
    }
    assert_eq!(record_list(&rig), before, "nothing was re-run");

    // A clean file that loses a tie attaches to the winner through `arrival_case`.
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = rig.doc_id("a.qmd");
    let b0 = rig.blob_of("HEAD", "a.qmd");
    let winner = foreign_doc_below(&rig, &d, A).await;
    let gen_hub = rig.entry_for("a.qmd", &b0)[0].generation;
    register(&rig, "a.qmd", &b0, &winner, gen_hub);
    rig.settle().await;
    assert_eq!(
        rig.doc_id("a.qmd"),
        winner,
        "the pointer flips to the winner"
    );
    assert_eq!(rig.read("a.qmd"), A, "equal text: the disk is unchanged");
    let rec = record_list(&rig)
        .into_iter()
        .find(|(_, _, files)| files == &["a.qmd".to_string()])
        .expect("a record for the re-evaluation");
    assert_eq!(rec.1, "-", "a forced re-evaluation has no row: {rec:?}");
    let full = rig
        .ctx
        .git_status()
        .decisions
        .into_iter()
        .find(|d| d.files == ["a.qmd".to_string()])
        .unwrap();
    assert_eq!(full.arrival.as_deref(), Some("attach"), "{full:?}");
    // The owner commits (row 3 relabels) and everything converges.
    commit_synced_edit(&rig).await;
    let b1 = blob_id(EDIT.as_bytes());
    assert_eq!(rig.doc_id("a.qmd"), winner);
    assert_eq!(rig.text("a.qmd").await, EDIT);
    assert_eq!(rig.read("a.qmd"), EDIT);
    assert!(rig.entry_for("a.qmd", &b1).iter().any(|e| e.doc == winner));
}

/// F-71: a foreign sidecar change that lands between a decision's view and its own sidecar write is still
/// re-evaluated afterwards. Fails before GS-7: `remember_sidecar_heads` stored every current head.
#[tokio::test]
async fn a_foreign_change_during_a_decision_is_re_evaluated_afterwards() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let other_b = "# B\n\nother b\n";
    rig.git(&["switch", "-q", "-c", "other"]);
    rig.write("b.qmd", other_b);
    rig.git(&["commit", "-qam", "other b"]);
    rig.git(&["switch", "-q", "main"]);
    let b1 = rig.blob_of("other", "b.qmd");
    let winner = foreign_doc(rig.ctx.repo(), DocKind::Text, other_b.as_bytes()).await;
    let winner_id = winner.document_id().to_string();
    // The foreign peer registers a lower-generation document at b.qmd's new blob during the decision.
    let sidecar = rig.sidecar();
    let key = registry::registry_key("b.qmd", &b1, &winner_id).unwrap();
    let fired = Arc::new(std::sync::atomic::AtomicBool::new(false));
    *rig.ctx
        .git_epochs()
        .unwrap()
        .hooks
        .before_arrival_write
        .lock()
        .unwrap() = Some(Box::new(move |p| {
        if p == "b.qmd" && !fired.swap(true, Ordering::SeqCst) {
            sidecar.with_document(|d| {
                d.transact::<_, _, automerge::AutomergeError>(|tx| {
                    regdoc::apply_in(
                        tx,
                        &[RegistryOp::Put {
                            key: key.clone(),
                            generation: 0,
                        }],
                    );
                    Ok(())
                })
                .unwrap();
            });
        }
    }));
    rig.git(&["switch", "-q", "other"]);
    rig.settle().await;
    rig.settle().await;
    assert_eq!(
        rig.doc_id("b.qmd"),
        winner_id,
        "re-evaluated for the foreign change"
    );
    assert_eq!(rig.read("b.qmd"), other_b);
}

/// A sidecar change that lands while the gate is closed is neither repaired nor re-evaluated until it opens.
#[tokio::test]
async fn repair_waits_for_the_gate() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let g = rig.ctx.git_epochs().unwrap();
    let (doc, b0, generation) = g.attachment("a.qmd").unwrap();
    let lock = rig.dir.join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    let b1 = blob_id(b"# A\n\nsome other blob\n");
    peer_relabel(&rig, "a.qmd", &b0, &b1, &doc, generation.unwrap());
    rig.settle().await;
    assert!(
        rig.entry_for("a.qmd", &b0).is_empty(),
        "not repaired while the gate is closed"
    );
    std::fs::remove_file(&lock).unwrap();
    rig.settle().await;
    assert_eq!(
        rig.entry_for("a.qmd", &b0).len(),
        1,
        "repaired once it opens"
    );
}

// ---------------------------------------------------------------- GS-10: the discard change message

/// `(message, time)` of every change a document gained since `heads`.
async fn changes_since(
    rig: &Rig,
    doc: &str,
    heads: &[automerge::ChangeHash],
) -> Vec<(Option<String>, i64)> {
    rig.handle(doc).await.with_document(|d| {
        d.get_changes(heads)
            .into_iter()
            .map(|c| (c.message().map(String::from), c.timestamp()))
            .collect()
    })
}

fn unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// The owner's row 2 merge commits with the constant message and a time in Unix seconds (decision AX), also after
/// the document is saved and loaded.
#[tokio::test]
async fn the_row_2_merge_carries_the_discard_message_and_a_time() {
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = dirty_synced(&rig).await;
    let before = rig.handle(&d).await.with_document(|d| d.get_heads());
    rig.git(&["stash"]);
    rig.settle().await;
    assert_eq!(row_of(&rig, "a.qmd"), "2");
    let changes = changes_since(&rig, &d, &before).await;
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].0.as_deref(), Some("git:discarded"));
    assert!((changes[0].1 - unix_seconds()).abs() <= 60, "{changes:?}");
    // The message survives save and load.
    let saved = rig.handle(&d).await.with_document(|d| d.save());
    let loaded = Automerge::load(&saved).unwrap();
    let from_load: Vec<_> = loaded
        .get_changes(&before)
        .into_iter()
        .map(|c| (c.message().map(String::from), c.timestamp()))
        .collect();
    assert_eq!(from_load, changes);
}

/// The binary sync carries it too.
#[tokio::test]
async fn restoring_a_tracked_binary_carries_the_discard_message() {
    let rig = Rig::new(
        DiskWritePolicy::WriteBack,
        &[("a.qmd", A.as_bytes()), ("logo.png", &[1, 2, 3, 4, 5])],
    )
    .await;
    std::fs::write(rig.dir.join("logo.png"), [9, 9, 9]).unwrap();
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    let d = rig.doc_id("logo.png");
    let before = rig.handle(&d).await.with_document(|d| d.get_heads());
    rig.git(&["restore", "logo.png"]);
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    rig.settle().await;
    assert_eq!(row_of(&rig, "logo.png"), "2");
    let changes = changes_since(&rig, &d, &before).await;
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].0.as_deref(), Some("git:discarded"));
    assert!((changes[0].1 - unix_seconds()).abs() <= 60, "{changes:?}");
}

/// Nothing else carries it: a row 1 edit, a row 3 relabel's pre-sync, and a second sync after the discard.
#[tokio::test]
async fn no_other_change_carries_the_discard_message() {
    // Row 1: an ordinary edit synced from disk.
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = rig.doc_id("a.qmd");
    let before = rig.handle(&d).await.with_document(|d| d.get_heads());
    rig.write("a.qmd", EDIT);
    rig.ctx.sync_all().await;
    let changes = changes_since(&rig, &d, &before).await;
    assert!(!changes.is_empty());
    assert!(changes.iter().all(|c| c.0.is_none()), "row 1: {changes:?}");

    // Row 3: commit an unsynced edit; the pre-relabel sync merges it.
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = rig.doc_id("a.qmd");
    let before = rig.handle(&d).await.with_document(|d| d.get_heads());
    rig.write("a.qmd", EDIT);
    rig.git(&["commit", "-qam", "edit a"]);
    rig.settle().await;
    assert_eq!(row_of(&rig, "a.qmd"), "3");
    let changes = changes_since(&rig, &d, &before).await;
    assert!(!changes.is_empty());
    assert!(changes.iter().all(|c| c.0.is_none()), "row 3: {changes:?}");

    // A second sync after a discard adds nothing.
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = dirty_synced(&rig).await;
    rig.git(&["reset", "--hard"]);
    rig.settle().await;
    let after = rig.handle(&d).await.with_document(|d| d.get_heads());
    past_the_mtime_skip().await;
    rig.ctx.sync_all().await;
    assert!(changes_since(&rig, &d, &after).await.is_empty());
}

/// The golden document: a Rust-saved document after a row 2 merge, read by a JavaScript test. `UPDATE_GOLDEN=1`
/// rewrites the two files.
#[tokio::test]
async fn the_committed_row_2_golden_carries_the_message() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ts-packages/quarto-git-epochs/fixtures/discard-marker");
    let rig = two_files(DiskWritePolicy::WriteBack).await;
    let d = dirty_synced(&rig).await;
    let before = rig.handle(&d).await.with_document(|d| d.get_heads());
    rig.git(&["reset", "--hard"]);
    rig.settle().await;
    let changes = changes_since(&rig, &d, &before).await;
    assert_eq!(changes.len(), 1, "{changes:?}");
    if std::env::var("UPDATE_GOLDEN").as_deref() == Ok("1") {
        // A document holding just the one change: fork at the heads before the discard is not what JavaScript
        // reads, so save the whole document and let the JavaScript test pick the last change.
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = rig.handle(&d).await.with_document(|d| d.save());
        std::fs::write(dir.join("hub-row2.bin"), bytes).unwrap();
        std::fs::write(
            dir.join("hub-row2.json"),
            format!(
                "{{ \"message\": \"git:discarded\", \"time\": {} }}\n",
                changes[0].1
            ),
        )
        .unwrap();
    }
    let on_disk = Automerge::load(&std::fs::read(dir.join("hub-row2.bin")).unwrap()).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("hub-row2.json")).unwrap()).unwrap();
    let last = on_disk.get_changes(&[]).into_iter().last().unwrap().clone();
    assert_eq!(last.message(), Some("git:discarded"));
    assert_eq!(Some(last.timestamp()), json["time"].as_i64());
}
