//! Pins `verify_backups` progress-emission throttling: the callback
//! must not fire (with a full `rows.clone()`) after every repository
//! — that is O(n^2) clone traffic. Emissions are batched (at most
//! every 64 repos) plus one final emit when dirty since the last.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use gosh_core::plan::PlannedRepo;
use gosh_core::types::GitHubRepo;
use gosh_services::backup::{BackupControl, VerifyRow, VerifyStatus, verify_backups};
use std::path::Path;
use std::sync::{Arc, Mutex};

fn planned(count: usize, root: &Path) -> Vec<PlannedRepo> {
    (0..count)
        .map(|i| {
            let name = format!("repo-{i:04}");
            PlannedRepo {
                repo: GitHubRepo {
                    id: i as i64,
                    name: name.clone(),
                    full_name: format!("owner/{name}"),
                    ..Default::default()
                },
                // Missing dirs: verify_one stats only, no git subprocess.
                path: root.join("owner").join(&name),
                pre_failed: None,
            }
        })
        .collect()
}

fn run(count: usize) -> (usize, Vec<VerifyRow>) {
    let root = std::env::temp_dir().join(format!(
        "gosh-verify-emissions-{}-{count}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let emissions = Arc::new(Mutex::new(Vec::<Vec<VerifyRow>>::new()));
    let seen = Arc::clone(&emissions);
    let control = BackupControl::default();
    let rows = verify_backups(&planned(count, &root), &control, move |rows| {
        seen.lock().unwrap().push(rows);
    });
    let recorded = emissions.lock().unwrap();
    let last = recorded.last().cloned().unwrap_or_default();
    let calls = recorded.len();
    drop(recorded);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(rows.len(), count);
    assert_eq!(last.len(), count, "final emission must carry all rows");
    (calls, last)
}

#[test]
fn emissions_are_batched_for_large_batches() {
    let (calls, last) = run(200);
    assert!(
        calls <= 5,
        "expected <=5 emissions for 200 repos, got {calls}"
    );
    assert!(last.iter().all(|r| r.status == VerifyStatus::Missing));
    assert!(last.windows(2).all(|w| w[0].repo_id < w[1].repo_id));
}

#[test]
fn edge_batch_sizes_emit_exactly() {
    // N=0: no rows, no emissions (final-if-dirty must not fire).
    let (calls, last) = run(0);
    assert_eq!(calls, 0, "N=0 must not emit");
    assert!(last.is_empty());
    // N=64: exactly one boundary emit, no duplicate final emit.
    let (calls, last) = run(64);
    assert_eq!(calls, 1, "N=64 must emit exactly once");
    assert_eq!(last.len(), 64);
    // N=65: boundary emit at 64 plus final-if-dirty.
    let (calls, last) = run(65);
    assert_eq!(calls, 2, "N=65 must emit at 64 plus final");
    assert_eq!(last.len(), 65);
}

#[test]
fn pre_cancelled_control_emits_nothing_and_returns_no_rows() {
    let root = std::env::temp_dir().join(format!(
        "gosh-verify-emissions-cancel-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let emissions = Arc::new(Mutex::new(Vec::<Vec<VerifyRow>>::new()));
    let seen = Arc::clone(&emissions);
    let control = BackupControl::default();
    control
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let rows = verify_backups(&planned(10, &root), &control, move |rows| {
        seen.lock().unwrap().push(rows);
    });
    assert!(rows.is_empty(), "cancelled verify returns no rows");
    assert_eq!(emissions.lock().unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn small_batch_emits_exactly_once_at_the_end() {
    let (calls, last) = run(3);
    assert_eq!(calls, 1, "N=3 must emit exactly once (the final emit)");
    assert_eq!(last.len(), 3);
    assert!(last.iter().all(|r| r.status == VerifyStatus::Missing));
}
