//! channel-probe: measures verify/backup emission payloads and
//! async-channel queue behaviour. Read-only w.r.t. production code:
//! links gosh-core/gosh-services by path, builds synthetic plans in
//! temp dirs, never touches the network.
//!
//! Payload byte accounting (used everywhere below): a cloned
//! `Vec<Row>` costs `len * size_of::<Row>()` for the Vec buffer
//! (clone capacity == len) plus each heap `String`'s `len()` bytes.
//! Allocator rounding / String capacity slack are excluded; see the
//! evidence report for the discussion.

use gosh_core::plan::PlannedRepo;
use gosh_core::types::{GitHubOwner, GitHubRepo};
use gosh_services::backup::{
    BackupControl, BackupRow, EngineSnapshot, VerifyRow, verify_backups,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn verify_vec_bytes(v: &[VerifyRow]) -> u64 {
    let rows = v.len() as u64 * std::mem::size_of::<VerifyRow>() as u64;
    let heap: u64 = v
        .iter()
        .map(|r| (r.full_name.len() + r.detail.len()) as u64)
        .sum();
    rows + heap
}

fn backup_rows_bytes(rows: &[BackupRow]) -> u64 {
    let buf = rows.len() as u64 * std::mem::size_of::<BackupRow>() as u64;
    let heap: u64 = rows
        .iter()
        .map(|r| (r.full_name.len() + r.error.len()) as u64)
        .sum();
    buf + heap
}

fn make_repo(i: i64) -> GitHubRepo {
    GitHubRepo {
        id: i,
        name: format!("repo-{i:04}"),
        full_name: format!("octocat/repo-{i:04}"),
        clone_url: format!("https://github.com/octocat/repo-{i:04}.git"),
        owner: GitHubOwner {
            login: "octocat".to_string(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Definitive scratch root for this run (removed on exit paths that
/// created it; content is only empty/missing dirs and tiny repos).
fn scratch_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "gosh-channel-probe-{}-{}",
        std::process::id(),
        tag
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create scratch root");
    root
}

fn planned_missing(n: usize, root: &std::path::Path) -> Vec<PlannedRepo> {
    (0..n)
        .map(|i| {
            let repo = make_repo(i as i64);
            PlannedRepo {
                path: root.join("octocat").join(format!("repo-{i:04}")),
                repo,
                pre_failed: None,
            }
        })
        .collect()
}

fn planned_prefailed(n: usize, root: &std::path::Path) -> Vec<PlannedRepo> {
    let mut v = planned_missing(n, root);
    for p in &mut v {
        p.pre_failed = Some("Duplicate destination. Group by owner or select one repository.".to_string());
    }
    v
}

fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.partial_cmp(b).expect("no NaN"));
    let m = xs.len() / 2;
    if xs.len() % 2 == 1 {
        xs[m]
    } else {
        (xs[m - 1] + xs[m]) / 2.0
    }
}

// ---------------------------------------------------------------------
// Part A: verify_backups emission cadence and clone volume
// ---------------------------------------------------------------------

struct VerifyRun {
    wall_ms: f64,
    emissions: usize,
    total_cloned_rows: u64,
    total_cloned_bytes: u64,
    final_rows: usize,
    final_bytes: u64,
    first_payload_bytes: u64,
    last_is_full: bool,
}

fn time_verify(planned: &[PlannedRepo]) -> VerifyRun {
    let control = BackupControl::default();
    let mut emissions = 0usize;
    let mut total_cloned_rows = 0u64;
    let mut total_cloned_bytes = 0u64;
    let mut first_payload_bytes = 0u64;
    let start = Instant::now();
    let rows = verify_backups(planned, &control, |snap: Vec<VerifyRow>| {
        if emissions == 0 {
            first_payload_bytes = verify_vec_bytes(&snap);
        }
        emissions += 1;
        total_cloned_rows += snap.len() as u64;
        total_cloned_bytes += verify_vec_bytes(&snap);
    });
    let wall = start.elapsed();
    VerifyRun {
        wall_ms: wall.as_secs_f64() * 1e3,
        emissions,
        total_cloned_rows,
        total_cloned_bytes,
        final_rows: rows.len(),
        final_bytes: verify_vec_bytes(&rows),
        first_payload_bytes,
        last_is_full: rows.len() == planned.len(),
    }
}

fn part_a() {
    println!("== Part A: verify_backups (counting callback, real gosh-services) ==");
    println!(
        "size_of::<VerifyRow>() = {} B, size_of::<BackupRow>() = {} B, size_of::<EngineSnapshot>() = {} B, size_of::<PlannedRepo>() = {} B",
        std::mem::size_of::<VerifyRow>(),
        std::mem::size_of::<BackupRow>(),
        std::mem::size_of::<EngineSnapshot>(),
        std::mem::size_of::<PlannedRepo>()
    );
    let root = scratch_root("a");
    for (label, make) in [
        ("prefailed (no FS/git)", planned_prefailed as fn(usize, &std::path::Path) -> Vec<PlannedRepo>),
        ("missing-dir (stat only)", planned_missing),
    ] {
        for &n in &[100usize, 1000usize] {
            let planned = make(n, &root);
            let runs: Vec<VerifyRun> = (0..3).map(|_| time_verify(&planned)).collect();
            let wall = median(runs.iter().map(|r| r.wall_ms).collect());
            let r = &runs[0];
            println!(
                "[A] {label} N={n}: median wall {wall:.2} ms | emissions {} | cloned rows {} (N(N+1)/2 = {}) | cloned bytes {} ({:.1} KiB) | final payload {} B | first payload {} B | final rows {} | last_is_full {}",
                r.emissions,
                r.total_cloned_rows,
                (n as u64) * (n as u64 + 1) / 2,
                r.total_cloned_bytes,
                r.total_cloned_bytes as f64 / 1024.0,
                r.final_bytes,
                r.first_payload_bytes,
                r.final_rows,
                r.last_is_full
            );
            // Clone-only cost of the final full Vec, isolated.
            let control = BackupControl::default();
            let full = verify_backups(&planned, &control, |_| {});
            let reps = 200u32;
            let t = Instant::now();
            let mut acc = 0usize;
            for _ in 0..reps {
                let c = full.clone();
                acc += std::hint::black_box(c.len());
            }
            let clone_ms = t.elapsed().as_secs_f64() * 1e3 / f64::from(reps);
            println!(
                "    clone-only: final Vec ({} rows, {} B) cloned in {clone_ms:.3} ms/clone (x{reps}, acc={acc}) => full verify clone volume ~ {} ms",
                full.len(),
                verify_vec_bytes(&full),
                clone_ms * n as f64 / 2.0
            );
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Calibrate realistic per-repo verify cadence on tiny local repos
/// (empty clone_url skips the remote check; fsck still runs).
/// Returns median ms per repo, or None if git is unavailable.
fn git_cadence() -> Option<f64> {
    let probe = std::process::Command::new("git")
        .arg("--version")
        .output()
        .ok()?;
    if !probe.status.success() {
        return None;
    }
    let root = scratch_root("git");
    let n = 5usize;
    let mut planned = Vec::new();
    for i in 0..n {
        let dir = root.join("octocat").join(format!("repo-{i:04}"));
        std::fs::create_dir_all(&dir).ok()?;
        let st = std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(&dir)
            .output()
            .ok()?;
        if !st.status.success() {
            let _ = std::fs::remove_dir_all(&root);
            return None;
        }
        let mut repo = make_repo(i as i64);
        repo.clone_url = String::new(); // skip remote-url check
        planned.push(PlannedRepo {
            path: dir,
            repo,
            pre_failed: None,
        });
    }
    let control = BackupControl::default();
    let mut stamps: Vec<Instant> = vec![Instant::now()];
    let rows = verify_backups(&planned, &control, |_rows: Vec<VerifyRow>| {
        stamps.push(Instant::now());
    });
    let _ = std::fs::remove_dir_all(&root);
    let gaps: Vec<f64> = stamps
        .windows(2)
        .map(|w| w[1].duration_since(w[0]).as_secs_f64() * 1e3)
        .collect();
    println!(
        "== git calibration: {} tiny repos, statuses {:?}, per-repo gaps (ms) {:?} ==",
        rows.len(),
        rows.iter().map(|r| r.status.label()).collect::<Vec<_>>(),
        gaps.iter().map(|g| (g * 100.0).round() / 100.0).collect::<Vec<_>>()
    );
    if gaps.len() >= 2 {
        // gaps[0] includes first repo from start; median of all gaps.
        Some(median(gaps))
    } else {
        None
    }
}

// ---------------------------------------------------------------------
// Part B: queue experiment (Rows-like growing payloads)
// ---------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Scheme {
    Unbounded,
    Bounded1TryTerminalTry,
    Bounded1TryTerminalBlocking,
    Bounded8Blocking,
}

impl Scheme {
    fn label(self) -> &'static str {
        match self {
            Scheme::Unbounded => "unbounded+blocking",
            Scheme::Bounded1TryTerminalTry => "bounded(1)+try_send, terminal try",
            Scheme::Bounded1TryTerminalBlocking => "bounded(1)+try_send, terminal blocking",
            Scheme::Bounded8Blocking => "bounded(8)+blocking",
        }
    }
}

enum Msg {
    Rows(Vec<VerifyRow>),
    Done,
}

fn template_row(i: usize) -> VerifyRow {
    VerifyRow {
        repo_id: i as i64,
        full_name: format!("octocat/repo-{i:04}"),
        status: gosh_services::backup::VerifyStatus::Missing,
        detail: format!(
            "No backup at /tmp/gosh-channel-probe-scratch/octocat/repo-{i:04}"
        ),
    }
}

/// Rows-like payload for message idx (0-based): idx+1 rows.
fn growing_payload(idx: usize) -> Vec<VerifyRow> {
    (0..=idx).map(template_row).collect()
}

fn fixed_payload(rows: usize) -> Vec<VerifyRow> {
    (0..rows).map(template_row).collect()
}

struct SimResult {
    wall_ms: f64,
    peak_depth: usize,
    peak_queued_bytes: u64,
    producer_stall_ms: f64,
    drops: u64,
    received: u64,
    done_received: bool,
    done_delay_ms: f64,
}

/// Producer sends `n_msgs` payloads (built by `build(idx)`) at
/// `producer_interval` spacing into an async-channel per `scheme`.
/// Consumer sleeps `consumer_delay` before each recv.
fn run_sim(
    scheme: Scheme,
    n_msgs: usize,
    consumer_delay: Duration,
    producer_interval: Duration,
    build: fn(usize) -> Vec<VerifyRow>,
) -> SimResult {
    let (tx, rx) = match scheme {
        Scheme::Unbounded => async_channel::unbounded::<Msg>(),
        Scheme::Bounded8Blocking => async_channel::bounded::<Msg>(8),
        _ => async_channel::bounded::<Msg>(1),
    };
    let tx_done = tx.clone();
    let queued_bytes = Arc::new(AtomicU64::new(0));
    let peak_bytes = Arc::new(AtomicU64::new(0));
    let drops = Arc::new(AtomicU64::new(0));
    let stall_ns = Arc::new(AtomicU64::new(0));
    let done_at = Arc::new(AtomicU64::new(0)); // consumer monotonic ms since start not needed; use Instant via channel below

    let producer = {
        let queued_bytes = Arc::clone(&queued_bytes);
        let peak_bytes = Arc::clone(&peak_bytes);
        let drops = Arc::clone(&drops);
        let stall_ns = Arc::clone(&stall_ns);
        let done_at = Arc::clone(&done_at);
        std::thread::spawn(move || {
            let mut note = |bytes: u64, peak: &Arc<AtomicU64>| {
                let cur = queued_bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
                peak.fetch_max(cur, Ordering::Relaxed);
            };
            for idx in 0..n_msgs {
                if producer_interval > Duration::ZERO {
                    std::thread::sleep(producer_interval);
                }
                let payload = build(idx);
                let bytes = verify_vec_bytes(&payload);
                let msg = Msg::Rows(payload);
                let t0 = Instant::now();
                match scheme {
                    Scheme::Unbounded | Scheme::Bounded8Blocking => {
                        let _ = tx.send_blocking(msg);
                        note(bytes, &peak_bytes);
                    }
                    Scheme::Bounded1TryTerminalTry | Scheme::Bounded1TryTerminalBlocking => {
                        match tx.try_send(msg) {
                            Ok(()) => note(bytes, &peak_bytes),
                            Err(async_channel::TrySendError::Full(_)) => {
                                drops.fetch_add(1, Ordering::Relaxed);
                            }
                            Err(async_channel::TrySendError::Closed(_)) => {
                                drops.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                }
                stall_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
            }
            // Terminal Done.
            let t0 = Instant::now();
            let blocked_terminal = matches!(
                scheme,
                Scheme::Unbounded
                    | Scheme::Bounded8Blocking
                    | Scheme::Bounded1TryTerminalBlocking
            );
            let sent = if blocked_terminal {
                tx_done.send_blocking(Msg::Done).is_ok()
            } else {
                match tx_done.try_send(Msg::Done) {
                    Ok(()) => true,
                    Err(_) => false,
                }
            };
            let wait = t0.elapsed();
            stall_ns.fetch_add(wait.as_nanos() as u64, Ordering::Relaxed);
            // Encode: high bit set if terminal send itself blocked >1ms.
            if wait > Duration::from_millis(1) {
                done_at.store(1, Ordering::Relaxed);
            }
            let _ = sent;
        })
    };

    let (res_tx, res_rx) = std::sync::mpsc::sync_channel::<(u64, bool, usize, Instant)>(1);
    let consumer = {
        let queued_bytes = Arc::clone(&queued_bytes);
        std::thread::spawn(move || {
            let mut received = 0u64;
            let mut done_received = false;
            let mut done_instant: Option<Instant> = None;
            let mut peak_depth = 0usize;
            loop {
                if consumer_delay > Duration::ZERO {
                    std::thread::sleep(consumer_delay);
                }
                peak_depth = peak_depth.max(rx.len());
                match rx.recv_blocking() {
                    Ok(Msg::Rows(rows)) => {
                        let b = verify_vec_bytes(&rows) as u64;
                        queued_bytes.fetch_sub(b, Ordering::Relaxed);
                        received += 1;
                    }
                    Ok(Msg::Done) => {
                        done_received = true;
                        done_instant = Some(Instant::now());
                        break;
                    }
                    Err(_) => break, // closed
                }
            }
            let _ = res_tx.send((received, done_received, peak_depth, done_instant.unwrap_or_else(Instant::now)));
        })
    };

    let send_start = Instant::now();
    let _ = producer.join();
    let (received, done_received, peak_depth, _done_instant) = res_rx
        .recv()
        .expect("consumer result");
    let _ = consumer.join();
    let wall = send_start.elapsed();
    // done_delay: bounded-blocking terminal waits for a slot. We
    // report it via the producer-side wait (>1ms flag) plus wall
    // accounting in SimResult.done_delay_ms (producer wait total is
    // already in stall; here expose flag-encoded value).
    let terminal_blocked = done_at.load(Ordering::Relaxed) == 1;
    SimResult {
        wall_ms: wall.as_secs_f64() * 1e3,
        peak_depth,
        peak_queued_bytes: peak_bytes.load(Ordering::Relaxed),
        producer_stall_ms: stall_ns.load(Ordering::Relaxed) as f64 / 1e6,
        drops: drops.load(Ordering::Relaxed),
        received,
        done_received,
        done_delay_ms: if terminal_blocked { 1.0 } else { 0.0 },
    }
}

fn part_b(git_ms: Option<f64>) {
    println!("== Part B: queue experiment (growing Rows payloads, n_msgs=80) ==");
    println!("payload bytes: msg0 (1 row) = {} B, msg79 (80 rows) = {} B, final full snapshot (1000 rows) = {} B",
        verify_vec_bytes(&growing_payload(0)),
        verify_vec_bytes(&growing_payload(79)),
        verify_vec_bytes(&fixed_payload(1000)));
    let schemes = [
        Scheme::Unbounded,
        Scheme::Bounded1TryTerminalTry,
        Scheme::Bounded1TryTerminalBlocking,
        Scheme::Bounded8Blocking,
    ];
    // Burst producer (fast-path verify cadence ceiling: ~no interval).
    for &delay_ms in &[0u64, 50, 200] {
        for s in schemes {
            let r = run_sim(
                s,
                80,
                Duration::from_millis(delay_ms),
                Duration::ZERO,
                growing_payload,
            );
            println!(
                "[B burst] {:38} consumer_delay={delay_ms:3}ms wall={:8.1}ms peak_depth={:3} peak_queued={:9} B ({:6.1} KiB) producer_stall={:8.1}ms drops={} received={} done={} terminal_blocked={}",
                s.label(),
                r.wall_ms,
                r.peak_depth,
                r.peak_queued_bytes,
                r.peak_queued_bytes as f64 / 1024.0,
                r.producer_stall_ms,
                r.drops,
                r.received,
                r.done_received,
                r.done_delay_ms > 0.0
            );
        }
    }
    // Producer at measured git verify cadence (or 20ms fallback).
    let interval_ms = git_ms.unwrap_or(20.0);
    let interval = Duration::from_secs_f64(interval_ms / 1000.0);
    println!(
        "[B cadence] producer interval = {interval_ms:.1} ms/repo ({}), consumer 50ms/item",
        if git_ms.is_some() { "measured on tiny local repos" } else { "fallback 20ms" }
    );
    for s in schemes {
        let r = run_sim(s, 80, Duration::from_millis(50), interval, growing_payload);
        println!(
            "[B cadence] {:38} wall={:8.1}ms peak_depth={:3} peak_queued={:9} B ({:6.1} KiB) producer_stall={:8.1}ms drops={} received={} done={} terminal_blocked={}",
            s.label(),
            r.wall_ms,
            r.peak_depth,
            r.peak_queued_bytes,
            r.peak_queued_bytes as f64 / 1024.0,
            r.producer_stall_ms,
            r.drops,
            r.received,
            r.done_received,
            r.done_delay_ms > 0.0
        );
    }
}

// ---------------------------------------------------------------------
// Part C: backup snapshot cadence (compressed-time sim + analytic)
// ---------------------------------------------------------------------

fn backup_snapshot_bytes(n: usize) -> u64 {
    // Representative BackupRows: full_name ~17 B, error empty (queued/
    // cloning) or ~30 B (failed). Use queued-empty as typical mid-run.
    let rows: Vec<BackupRow> = (0..n)
        .map(|i| BackupRow {
            repo_id: i as i64,
            full_name: format!("octocat/repo-{i:04}"),
            status: gosh_services::backup::RowStatus::Queued,
            error: String::new(),
        })
        .collect();
    backup_rows_bytes(&rows) + std::mem::size_of::<EngineSnapshot>() as u64
}

fn part_c() {
    println!("== Part C: backup snapshots (500ms tick / 120ms ZIP) ==");
    for &n in &[100usize, 1000usize] {
        let snap = backup_snapshot_bytes(n);
        println!(
            "[C analytic] N={n}: one EngineSnapshot payload ~= {snap} B ({:.1} KiB) [rows buffer + heap strings]",
            snap as f64 / 1024.0
        );
        for (label, cadence_ms) in [("steady tick", 500u64), ("ZIP phase", 120u64)] {
            for stall_s in [10u64, 60] {
                let depth = stall_s * 1000 / cadence_ms;
                let retained = depth as u64 * snap;
                println!(
                    "    {label} cadence {cadence_ms}ms, consumer stall {stall_s}s => unbounded depth ~{depth} snapshots, retained ~{retained} B ({:.2} MiB)",
                    retained as f64 / 1048576.0
                );
            }
            println!(
                "    {label} cadence {cadence_ms}ms, bounded(1)+try_send => depth <=1, retained < {} B; total cloned volume over 60s stall+run ~ {:.1} MiB (snapshots produced, dropped or not, clone already paid) [analytic: 60000/{cadence_ms} x {snap} B]",
                snap,
                (60000 / cadence_ms) as f64 * snap as f64 / 1048576.0
            );
        }
    }
    // Compressed-time sim: 10x speed (50ms / 12ms producer, 500ms
    // initial consumer stall, then instant drain). Fixed N=1000
    // payload via closure adapter: build() index ignored.
    println!("[C sim] compressed 10x, fixed 1000-row payloads, unbounded vs bounded(1)+try:");
    // Fixed-payload builder through run_sim's fn pointer: use a
    // dedicated small sim instead (run_sim builds by index).
    for (label, interval_ms) in [("steady 50ms (=500ms real)", 50u64), ("ZIP 12ms (=120ms real)", 12u64)] {
        for scheme in [Scheme::Unbounded, Scheme::Bounded1TryTerminalBlocking] {
            // n_msgs chosen so producer runtime ~1.2s at interval.
            let n_msgs = (1200 / interval_ms.max(1)) as usize;
            let r = run_sim_fixed(
                scheme,
                n_msgs,
                Duration::from_millis(500),
                Duration::from_millis(interval_ms),
                1000,
            );
            println!(
                "    [C sim] {label} {:38} peak_depth={:3} peak_queued~{} B ({:.2} MiB) drops={} received={} done={} wall={:.0}ms",
                scheme.label(),
                r.peak_depth,
                r.peak_queued_bytes,
                r.peak_queued_bytes as f64 / 1048576.0,
                r.drops,
                r.received,
                r.done_received,
                r.wall_ms
            );
        }
    }
}

/// Like run_sim but every payload is a fixed `rows`-row snapshot and
/// the consumer stalls `initial_stall` once, then drains instantly.
fn run_sim_fixed(
    scheme: Scheme,
    n_msgs: usize,
    initial_stall: Duration,
    producer_interval: Duration,
    rows: usize,
) -> SimResult {
    let (tx, rx) = match scheme {
        Scheme::Unbounded => async_channel::unbounded::<Msg>(),
        _ => async_channel::bounded::<Msg>(1),
    };
    let tx_done = tx.clone();
    let queued_bytes = Arc::new(AtomicU64::new(0));
    let peak_bytes = Arc::new(AtomicU64::new(0));
    let drops = Arc::new(AtomicU64::new(0));
    let producer = {
        let queued_bytes = Arc::clone(&queued_bytes);
        let peak_bytes = Arc::clone(&peak_bytes);
        let drops = Arc::clone(&drops);
        std::thread::spawn(move || {
            for _ in 0..n_msgs {
                std::thread::sleep(producer_interval);
                let payload = fixed_payload(rows);
                let bytes = verify_vec_bytes(&payload);
                match scheme {
                    Scheme::Unbounded => {
                        let _ = tx.send_blocking(Msg::Rows(payload));
                        let cur = queued_bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
                        peak_bytes.fetch_max(cur, Ordering::Relaxed);
                    }
                    _ => match tx.try_send(Msg::Rows(payload)) {
                        Ok(()) => {
                            let cur = queued_bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
                            peak_bytes.fetch_max(cur, Ordering::Relaxed);
                        }
                        Err(_) => {
                            drops.fetch_add(1, Ordering::Relaxed);
                        }
                    },
                }
            }
            let _ = tx_done.send_blocking(Msg::Done);
        })
    };
    let consumer = {
        let queued_bytes = Arc::clone(&queued_bytes);
        std::thread::spawn(move || {
            std::thread::sleep(initial_stall);
            let mut received = 0u64;
            let mut done = false;
            let mut peak_depth = 0usize;
            loop {
                peak_depth = peak_depth.max(rx.len());
                match rx.recv_blocking() {
                    Ok(Msg::Rows(r)) => {
                        queued_bytes.fetch_sub(verify_vec_bytes(&r), Ordering::Relaxed);
                        received += 1;
                    }
                    Ok(Msg::Done) => {
                        done = true;
                        break;
                    }
                    Err(_) => break,
                }
            }
            (received, done, peak_depth)
        })
    };
    let t0 = Instant::now();
    let _ = producer.join();
    let (received, done, peak_depth) = consumer.join().expect("consumer panicked");
    SimResult {
        wall_ms: t0.elapsed().as_secs_f64() * 1e3,
        peak_depth,
        peak_queued_bytes: peak_bytes.load(Ordering::Relaxed),
        producer_stall_ms: 0.0,
        drops: drops.load(Ordering::Relaxed),
        received,
        done_received: done,
        done_delay_ms: 0.0,
    }
}

// ---------------------------------------------------------------------
// Part D (regression-soak): repeated verify_backups loop, self RSS
// ---------------------------------------------------------------------

fn self_vmrss_vmhwm_kib() -> (u64, u64) {
    let text = std::fs::read_to_string("/proc/self/status").expect("read /proc/self/status");
    let mut rss = 0u64;
    let mut hwm = 0u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            rss = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("VmHWM:") {
            hwm = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
        }
    }
    (rss, hwm)
}

fn part_loop() {
    // Threshold (pre-registered): retained growth = VmRSS(after iter20)
    // - VmRSS(after iter1 warmup). PASS if <= 2048 KiB (allocator noise
    // band; one iter's retained payload would be ~32 KiB, so a true
    // per-iter leak of one final payload x19 would be ~0.6 MiB below
    // this -- also report per-iter delta so the slope is visible).
    println!("== Part D: repeated verify_backups x20, N=200 missing-dir (self /proc) ==");
    let root = scratch_root("loop");
    let planned = planned_missing(200, &root);
    let (rss0, hwm0) = self_vmrss_vmhwm_kib();
    println!("[D] before loop: VmRSS={rss0} KiB VmHWM={hwm0} KiB");
    let mut rss_after1: Option<u64> = None;
    for iter in 1..=20u32 {
        let r = time_verify(&planned);
        let (rss, hwm) = self_vmrss_vmhwm_kib();
        if iter == 1 {
            rss_after1 = Some(rss);
        }
        println!(
            "[D] iter {iter:2}: wall {:.2} ms emissions {} cloned_rows {} cloned_bytes {} | VmRSS={} KiB VmHWM={} KiB final_rows={}",
            r.wall_ms, r.emissions, r.total_cloned_rows, r.total_cloned_bytes, rss, hwm, r.final_rows
        );
        std::hint::black_box(r.final_bytes);
    }
    let (rss20, hwm20) = self_vmrss_vmhwm_kib();
    let base = rss_after1.unwrap_or(rss0);
    let growth = rss20 as i64 - base as i64;
    println!(
        "[D] SUMMARY: VmRSS before={} KiB after1={} KiB after20={} KiB | retained_growth_iter1_to_20={} KiB (threshold <=2048 KiB) | VmHWM before={} KiB after20={} KiB | verdict={}",
        rss0,
        base,
        rss20,
        growth,
        hwm0,
        hwm20,
        if growth <= 2048 { "PASS" } else { "FAIL" }
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let which = args.get(1).map(|s| s.as_str()).unwrap_or("all");
    if which == "loop" {
        part_loop();
        return;
    }
    let _ = AtomicBool::new(false); // silence unused warnings if paths trimmed
    let mut git_ms: Option<f64> = None;
    if which == "all" || which == "a" || which == "b" {
        git_ms = git_cadence();
    }
    if which == "all" || which == "a" {
        part_a();
    }
    if which == "all" || which == "b" {
        part_b(git_ms);
    }
    if which == "all" || which == "c" {
        part_c();
    }
    if which == "git" {
        let _ = git_ms;
    }
}
