//! End-to-end checks ported from `tests/migration.gd` +
//! `tests/github_fixture.py` (the Godot suite). They exercise the
//! real service stack — HTTP against a loopback fixture, the system
//! `git` binary against a local origin, ZIP creation, and the
//! on-disk profile — without launching the GUI.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use gosh_core::plan::{eligible, plan};
use gosh_core::profile::{BackupOptions, Profile};
use gosh_core::types::GitHubRepo;
use gosh_services::backup::{BackupControl, RowStatus, run_backup};
use gosh_services::github::fetch_account;
use gosh_services::http::GitHubClient;
use gosh_services::oauth::{PollOutcome, poll_for_token, request_device_code};
use gosh_services::store::ProfileStore;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const TOKEN: &str = "fixture-session";

type RequestParts = (String, String, Vec<(String, String)>, String);

// ---------------------------------------------------------------------
// Loopback GitHub fixture (port of tests/github_fixture.py)
// ---------------------------------------------------------------------

struct Fixture {
    root: String,
}

fn start_fixture() -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    let polls = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let polls = Arc::clone(&polls);
                    std::thread::spawn(move || handle(stream, polls));
                }
                Err(_) => break,
            }
        }
    });
    Fixture { root }
}

fn reply(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        _ => "Not Found",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

fn read_request(stream: &mut TcpStream) -> Option<RequestParts> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find(&buf, b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 64 * 1024 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.lines();
    let request_line = lines.next()?.to_string();
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim().to_lowercase(), v.trim().to_string());
            if k == "content-length" {
                content_length = v.parse().unwrap_or(0);
            }
            headers.push((k, v));
        }
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Some((
        method,
        target,
        headers,
        String::from_utf8_lossy(&body).into_owned(),
    ))
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn form_value(body: &str, key: &str) -> Option<String> {
    body.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| url_decode(v))
    })
}

fn url_decode(text: &str) -> String {
    let bytes = text.replace('+', " ").into_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(value) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(value);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn handle(mut stream: TcpStream, polls: Arc<AtomicUsize>) {
    let Some((method, target, headers, body)) = read_request(&mut stream) else {
        return;
    };
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    match method.as_str() {
        "GET" => {
            if header(&headers, "authorization") != Some(&format!("Bearer {TOKEN}")[..]) {
                return reply(&mut stream, 401, r#"{"message":"Bad credentials"}"#);
            }
            match path.as_str() {
                "/user" => reply(&mut stream, 200, r#"{"login":"fixture","id":1}"#),
                "/user/repos" => {
                    let page: usize = form_value(&query, "page")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1);
                    let count = if page == 1 { 100 } else { 1 };
                    let repos: Vec<String> = (0..count)
                        .map(|i| {
                            format!(
                                r#"{{"id":{},"name":"fixture-{i}","full_name":"fixture/repo-{i}","owner":{{"login":"fixture"}},"forks_count":{i},"stargazers_count":1,"size":1,"language":"GDScript","private":false,"description":"","updated_at":"2026-01-01","pushed_at":"2026-01-01"}}"#,
                                i + 100 * page
                            )
                        })
                        .collect();
                    reply(&mut stream, 200, &format!("[{}]", repos.join(",")));
                }
                "/user/orgs" | "/users/fixture/events" => reply(&mut stream, 200, "[]"),
                _ => reply(&mut stream, 404, "{}"),
            }
        }
        "POST" => {
            if form_value(&body, "client_id").as_deref()
                != Some(gosh_services::oauth::GITHUB_CLIENT_ID)
            {
                return reply(&mut stream, 400, "{}");
            }
            if path == "/login/device/code"
                && form_value(&body, "scope").as_deref() == Some("repo,read:user,read:org")
            {
                polls.store(0, Ordering::SeqCst);
                return reply(
                    &mut stream,
                    200,
                    r#"{"user_code":"TEST-CODE","device_code":"fixture-device","interval":1,"expires_in":15,"verification_uri":"https://github.com/login/device"}"#,
                );
            }
            if path == "/login/oauth/access_token"
                && form_value(&body, "device_code").as_deref() == Some("fixture-device")
            {
                let count = polls.fetch_add(1, Ordering::SeqCst) + 1;
                if count == 1 {
                    return reply(&mut stream, 200, r#"{"error":"authorization_pending"}"#);
                }
                return reply(
                    &mut stream,
                    200,
                    &format!(r#"{{"access_token":"{TOKEN}"}}"#),
                );
            }
            reply(&mut stream, 400, "{}");
        }
        _ => reply(&mut stream, 404, "{}"),
    }
}

// ---------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gosh-e2e-{name}-{}-{}",
        std::process::id(),
        gosh_services::timeutil::random_hex(4)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .expect("git is required for these tests (it is an application requirement)");
    assert!(status.success(), "git {args:?} failed in {}", dir.display());
}

fn make_origin(root: &Path) -> PathBuf {
    let origin = root.join("origin");
    fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "-qb", "main"]);
    git(&origin, &["config", "user.name", "Fixture"]);
    git(
        &origin,
        &["config", "user.email", "fixture@example.invalid"],
    );
    git(&origin, &["config", "core.autocrlf", "false"]);
    // Clones inherit the *cloning* machine's autocrlf (Git for
    // Windows defaults to true), which would rewrite LF to CRLF in
    // the backup worktree and make content assertions
    // platform-dependent. Opt the fixture out of text conversion.
    fs::write(origin.join(".gitattributes"), "* -text\n").unwrap();
    fs::write(origin.join("example.txt"), "original\n").unwrap();
    fs::write(origin.join("skip.tmp"), "").unwrap();
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-qm", "initial"]);
    origin
}

fn example_repo(clone_url: &str) -> GitHubRepo {
    serde_json::from_value(serde_json::json!({
        "id": 1,
        "name": "example",
        "full_name": "fixture/example",
        "owner": {"login": "fixture"},
        "clone_url": clone_url,
        "visibility": "private",
        "private": true,
        "fork": false,
        "language": "GDScript",
        "description": "fixture",
        "archived": false,
        "stargazers_count": 7,
        "size": 4,
        "updated_at": "2026-01-01",
        "pushed_at": "2026-06-15T12:00:00Z"
    }))
    .unwrap()
}

fn options_for(destination: &Path) -> BackupOptions {
    BackupOptions {
        destination: destination.to_string_lossy().into_owned(),
        max_concurrent: 2,
        ..BackupOptions::default()
    }
}

fn run(
    repos: Vec<GitHubRepo>,
    options: BackupOptions,
) -> (
    gosh_core::profile::HistoryEntry,
    Vec<gosh_services::backup::EngineSnapshot>,
) {
    let planned = plan(&repos, &options);
    let control = gosh_services::backup::BackupControl::default();
    let mut snapshots = Vec::new();
    let entry = run_backup(planned, options, String::new(), control, |snap| {
        snapshots.push(snap);
    });
    (entry, snapshots)
}

// ---------------------------------------------------------------------
// Account + OAuth checks
// ---------------------------------------------------------------------

#[test]
fn rejected_pat_and_pagination() {
    let fixture = start_fixture();

    let bad = GitHubClient::with_roots("invalid-fixture", &fixture.root, &fixture.root);
    let error = fetch_account(&bad, &std::sync::atomic::AtomicBool::new(false)).unwrap_err();
    assert!(error.contains("401"), "expected 401 feedback, got: {error}");
    assert!(error.contains("Bad credentials"));

    let client = GitHubClient::with_roots(TOKEN, &fixture.root, &fixture.root);
    let account = fetch_account(&client, &std::sync::atomic::AtomicBool::new(false)).unwrap();
    assert_eq!(account.user.login, "fixture");
    assert_eq!(account.repos.len(), 101, "two pages: 100 + 1");
    assert!(account.warnings.is_empty(), "{:?}", account.warnings);
    assert!(account.unavailable.is_empty());
}

#[test]
fn oauth_device_flow_pending_then_token() {
    let fixture = start_fixture();
    let client = GitHubClient::with_roots("", &fixture.root, &fixture.root);
    let device = request_device_code(&client).unwrap();
    assert_eq!(device.user_code, "TEST-CODE");
    assert_eq!(device.interval, 1);
    assert_eq!(device.expires_in, 15);
    assert_eq!(
        poll_for_token(&client, &device.device_code).unwrap(),
        PollOutcome::Pending
    );
    assert_eq!(
        poll_for_token(&client, &device.device_code).unwrap(),
        PollOutcome::Token(TOKEN.to_string())
    );

    // The issued token then loads the account (Godot: _oauth -> login).
    let authed = GitHubClient::with_roots(TOKEN, &fixture.root, &fixture.root);
    assert_eq!(
        fetch_account(&authed, &std::sync::atomic::AtomicBool::new(false))
            .unwrap()
            .user
            .login,
        "fixture"
    );

    // A pre-cancelled load stops before any request is made.
    let cancelled = std::sync::atomic::AtomicBool::new(true);
    assert_eq!(
        fetch_account(&authed, &cancelled).unwrap_err(),
        "Cancelled."
    );
}

#[test]
fn legacy_profile_token_storage_and_history() {
    let dir = temp_dir("profile");
    let path = dir.join(gosh_core::profile::PROFILE_FILENAME);
    // The exact legacy profile written by tests/migration.gd.
    let legacy = format!(
        r#"{{"token":null,"settings":{{"theme":"dark","notifications":false,"defaultBackupLocation":{dest:?},"defaultBackupOptions":{{"maxConcurrent":2}}}},"backup_history":[{{"id":"legacy-run","date":"2026-01-01T00:00:00Z","repoCount":1,"totalSize":12,"duration":1000,"destination":{dest:?},"status":"complete","failedRepos":[],"options":{{}}}}]}}"#,
        dest = dir.to_string_lossy()
    );
    fs::write(&path, legacy).unwrap();

    let mut store = ProfileStore::at(path.clone());
    let mut profile = store.load();
    assert!(!profile.settings.notifications, "Legacy profile loaded");
    let options = profile.settings.starting_options();
    assert_eq!(options.max_concurrent, 2, "Legacy profile loaded");
    assert_eq!(
        options.destination,
        dir.to_string_lossy(),
        "Legacy profile loaded"
    );
    assert_eq!(profile.token(), None);

    // Rejected PATs must not be persisted: the app only saves after a
    // successful fetch; here we assert the token lands on disk once set.
    profile.set_token(Some(TOKEN.to_string()));
    store.save(&profile).unwrap();
    let mut reopened = ProfileStore::at(path.clone());
    let loaded = reopened.load();
    assert_eq!(loaded.token(), Some(TOKEN));
    assert_eq!(loaded.backup_history.len(), 1);
    assert_eq!(loaded.backup_history[0].id(), "legacy-run");

    // Theme is retained for each mode (Godot check loop).
    for mode in ["light", "dark", "system"] {
        let mut p = reopened.load();
        p.settings.theme = mode.to_string();
        reopened.save(&p).unwrap();
        let mut again = ProfileStore::at(path.clone());
        assert_eq!(again.load().settings.theme, mode, "Theme retained: {mode}");
    }
    let _ = fs::remove_dir_all(&dir);
    let _ = Profile::fresh();
}

// ---------------------------------------------------------------------
// Backup engine checks
// ---------------------------------------------------------------------

#[test]
fn full_backup_zip_update_mirror_and_partial() {
    let root = temp_dir("backup");
    let origin = make_origin(&root);
    let repo = example_repo(&origin.to_string_lossy());

    // Fork/archived inclusion policies gate the batch (Godot _start).
    let mut options = options_for(&root.join("backup"));
    let mut archived = repo.clone();
    archived.archived = true;
    assert!(!eligible(&archived, &options), "Archive inclusion policy");
    let mut forked = repo.clone();
    forked.fork = true;
    options.include_forks = false;
    assert!(!eligible(&forked, &options), "Fork inclusion policy");
    options.include_forks = true;

    // Full backup with ZIP.
    options.create_zip = true;
    options.exclude_patterns = vec![".git".to_string(), "*.tmp".to_string()];
    // Two things of somebody else: beside the backup, and in the place of
    // a repository.
    fs::create_dir_all(root.join("backup/private")).unwrap();
    fs::write(root.join("backup/private/diary.txt"), "mine").unwrap();
    fs::create_dir_all(root.join("backup/fixture/taken")).unwrap();
    fs::write(root.join("backup/fixture/taken/notes.txt"), "mine").unwrap();
    let mut taken = repo.clone();
    taken.id = 3;
    taken.name = "taken".to_string();
    taken.full_name = "fixture/taken".to_string();
    let (entry, _) = run(vec![taken, repo.clone()], options.clone());
    assert_eq!(entry.failed_repos(), ["fixture/taken"]);
    let zip_path = root.join(format!(
        "backup/fixture-backup-{}.zip",
        gosh_services::timeutil::utc_today()
    ));
    let mut archive = zip::ZipArchive::new(fs::File::open(&zip_path).unwrap()).unwrap();
    for other in ["private/diary.txt", "fixture/taken/notes.txt"] {
        assert!(archive.by_name(other).is_err(), "{other} is no backup");
    }
    assert!(archive.by_name("fixture/example/example.txt").is_ok());
    drop(archive);
    fs::remove_dir_all(root.join("backup")).unwrap();

    let (entry, snapshots) = run(vec![repo.clone()], options.clone());
    assert_eq!(
        entry.status(),
        "complete",
        "failures: {:?}",
        entry.failed_repos()
    );
    assert_eq!(entry.repo_count(), 1);
    let last = snapshots.last().unwrap();
    assert!(!last.running);
    assert_eq!(last.rows[0].status, RowStatus::Complete);
    assert!(last.zip.is_none(), "the ZIP is over");
    assert!(
        snapshots.iter().any(|shown| shown.zip.is_some()),
        "people see that the ZIP is written"
    );
    let clone = root.join("backup/fixture/example");
    assert_eq!(
        fs::read_to_string(clone.join("example.txt")).unwrap(),
        "original\n",
        "Cloned file content"
    );

    let file = fs::File::open(&zip_path).expect("ZIP opens");
    let mut archive = zip::ZipArchive::new(file).unwrap();
    {
        let mut entry = archive
            .by_name("fixture/example/example.txt")
            .expect("Archive content");
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        assert_eq!(text, "original\n", "Archive content");
    }
    assert!(
        archive.by_name("fixture/example/skip.tmp").is_err(),
        "Archive excludes"
    );
    drop(archive);

    // Existing clone updates in place.
    fs::write(origin.join("example.txt"), "updated\n").unwrap();
    git(&origin, &["commit", "-qam", "update"]);
    let (entry, _) = run(vec![repo.clone()], options.clone());
    assert_eq!(entry.status(), "complete", "Existing clone updates");
    assert_eq!(
        fs::read_to_string(clone.join("example.txt")).unwrap(),
        "updated\n",
        "Existing clone updates"
    );

    // Mirror clone + mirror update.
    let mut mirror = options.clone();
    mirror.clone_type = "mirror".to_string();
    mirror.destination = root.join("mirrors").to_string_lossy().into_owned();
    mirror.create_zip = false;
    let (entry, _) = run(vec![repo.clone()], mirror.clone());
    assert_eq!(entry.status(), "complete", "Mirror clone");
    assert!(
        root.join("mirrors/fixture/example/HEAD").is_file(),
        "Mirror clone"
    );
    let (entry, _) = run(vec![repo.clone()], mirror.clone());
    assert_eq!(entry.status(), "complete", "Existing mirror updates");

    // Concurrent partial failure keeps going.
    let mut broken = repo.clone();
    broken.id = 2;
    broken.name = "missing".to_string();
    broken.full_name = "fixture/missing".to_string();
    broken.clone_url = root.join("absent").to_string_lossy().into_owned();
    let (entry, _) = run(vec![broken, repo.clone()], mirror.clone());
    assert_eq!(entry.status(), "partial", "Concurrent partial failure");
    assert_eq!(entry.failed_repos().len(), 1, "Concurrent partial failure");
    assert_eq!(entry.failed_repos()[0], "fixture/missing");

    // An update that fails leaves the earlier copy, and the ZIP has it.
    fs::remove_file(&zip_path).unwrap();
    let mut second = repo.clone();
    second.id = 4;
    second.name = "second".to_string();
    second.full_name = "fixture/second".to_string();
    let away = root.join("second");
    git(&root, &["clone", "-q", &origin.to_string_lossy(), "second"]);
    second.clone_url = away.to_string_lossy().into_owned();
    let both = vec![second, repo.clone()];
    let (entry, _) = run(both.clone(), options.clone());
    assert_eq!(entry.status(), "complete");
    fs::remove_dir_all(&away).unwrap();
    let (entry, _) = run(both, options);
    assert_eq!(entry.failed_repos(), ["fixture/second"]);
    let mut archive = zip::ZipArchive::new(fs::File::open(&zip_path).unwrap()).unwrap();
    assert!(archive.by_name("fixture/second/example.txt").is_ok());
    let _ = fs::remove_dir_all(&root);
}

/// A repository without a commit failed at every backup after the first one,
/// because git has nothing to pull.
#[test]
fn an_empty_repository_is_backed_up_every_time() {
    use gosh_services::backup::{VerifyStatus, verify_backups};
    let root = temp_dir("empty");
    let origin = root.join("origin");
    fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "-q", "--bare", "-b", "main"]);
    let repo = example_repo(&origin.to_string_lossy());
    let working = options_for(&root.join("backup"));
    let mut mirror = options_for(&root.join("mirrors"));
    mirror.clone_type = "mirror".to_string();
    for options in [&working, &mirror] {
        for time in ["first", "second"] {
            let (entry, shown) = run(vec![repo.clone()], options.clone());
            let row = &shown.last().unwrap().rows[0];
            assert_eq!(entry.status(), "complete", "{time}: {}", row.error);
        }
    }
    let planned = plan(std::slice::from_ref(&repo), &working);
    let rows = verify_backups(&planned, &BackupControl::default(), |_| {});
    assert_eq!(rows[0].status, VerifyStatus::Ok);

    // The first commit arrives like any other.
    let source = make_origin(&root.join("work"));
    git(&source, &["push", "-q", &origin.to_string_lossy(), "main"]);
    let (entry, _) = run(vec![repo.clone()], working.clone());
    assert_eq!(entry.status(), "complete");
    let copy = root.join("backup/fixture/example");
    assert!(copy.join("example.txt").is_file());

    // With commits here and none there, something was lost: people hear it.
    let empty = root.join("empty");
    fs::create_dir_all(&empty).unwrap();
    git(&empty, &["init", "-q", "--bare", "-b", "main"]);
    fs::rename(&origin, root.join("before")).unwrap();
    fs::rename(&empty, &origin).unwrap();
    let (entry, _) = run(vec![repo.clone()], working.clone());
    assert_eq!(entry.failed_repos(), ["fixture/example"]);
    assert!(copy.join("example.txt").is_file());

    // An empty copy of a repository that is gone is a failure as well.
    fs::remove_dir_all(&copy).unwrap();
    let (entry, _) = run(vec![repo.clone()], working.clone());
    assert_eq!(entry.status(), "complete");
    fs::remove_dir_all(&origin).unwrap();
    let (entry, _) = run(vec![repo], working);
    assert_eq!(entry.failed_repos(), ["fixture/example"]);
    let _ = fs::remove_dir_all(&root);
}

/// It was called a cancelled backup, although every repository was saved.
#[test]
fn cancelling_the_zip_keeps_the_backup() {
    let root = temp_dir("cancel-zip");
    let origin = make_origin(&root);
    let mut options = options_for(&root.join("backup"));
    options.create_zip = true;
    let repo = example_repo(&origin.to_string_lossy());
    let control = BackupControl::default();
    let mut last = None;
    let entry = run_backup(
        plan(&[repo], &options),
        options,
        String::new(),
        control.clone(),
        |shown| {
            if shown.zip.is_some() {
                control.cancel.store(true, Ordering::Relaxed);
            }
            last = Some(shown);
        },
    );
    let last = last.unwrap();
    assert_eq!(entry.status(), "partial");
    assert!(entry.failed_repos().is_empty());
    assert_eq!(last.rows[0].status, RowStatus::Complete);
    assert!(last.zip_failed);
    assert_eq!(last.message, gosh_services::archive::ERR_CANCELLED);
    let zips = fs::read_dir(root.join("backup")).unwrap();
    let mut names = zips.map(|entry| entry.unwrap().file_name());
    assert!(names.all(|name| name == "fixture"), "no half ZIP is left");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn history_accumulates_newest_first() {
    let root = temp_dir("history");
    let origin = make_origin(&root);
    let repo = example_repo(&origin.to_string_lossy());
    let options = options_for(&root.join("backup"));

    let path = root.join(gosh_core::profile::PROFILE_FILENAME);
    let mut store = ProfileStore::at(path.clone());
    let mut profile = store.load();
    // Seed the legacy entry like the Godot suite does.
    profile.push_history(gosh_core::profile::HistoryEntry::new(
        "legacy-run".to_string(),
        "2026-01-01T00:00:00Z".to_string(),
        1,
        12,
        1000,
        root.to_string_lossy().into_owned(),
        "complete",
        vec![],
        &gosh_core::profile::StoredOptions::default(),
    ));
    for _ in 0..5 {
        let (entry, _) = run(vec![repo.clone()], options.clone());
        assert_eq!(entry.status(), "complete");
        profile.push_history(entry);
        store.save(&profile).unwrap();
    }
    let mut reopened = ProfileStore::at(path);
    let loaded = reopened.load();
    assert_eq!(loaded.backup_history.len(), 6, "History persists");
    assert_eq!(
        loaded.backup_history.last().unwrap().id(),
        "legacy-run",
        "History persists"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cancel_leaves_queued_repos_untouched() {
    let root = temp_dir("cancel");
    let origin = make_origin(&root);
    let repo = example_repo(&origin.to_string_lossy());
    let mut second = repo.clone();
    second.id = 2;
    second.name = "second".to_string();
    second.full_name = "fixture/second".to_string();

    let mut options = options_for(&root.join("backup"));
    options.max_concurrent = 1;
    let planned = plan(&[repo, second], &options);
    let cancel = gosh_services::backup::BackupControl::default();
    let cancel_from_ui = Arc::clone(&cancel.cancel);
    let final_rows = Arc::new(std::sync::Mutex::new(Vec::new()));
    let final_rows_sink = Arc::clone(&final_rows);
    let entry = run_backup(planned, options, String::new(), cancel, move |snap| {
        // Cancel as soon as work has visibly started (the Godot
        // suite sets backup.cancelled right after start()).
        if snap
            .rows
            .first()
            .is_some_and(|r| r.status != RowStatus::Queued)
        {
            cancel_from_ui.store(true, Ordering::Relaxed);
        }
        if !snap.running
            && let Ok(mut rows) = final_rows_sink.lock()
        {
            *rows = snap.rows;
        }
    });
    assert_eq!(
        entry.status(),
        "cancelled",
        "Cancel leaves queued repositories untouched"
    );
    let rows = final_rows.lock().unwrap().clone();
    assert_eq!(rows.len(), 2, "final snapshot");
    assert_eq!(
        rows[1].status,
        RowStatus::Cancelled,
        "second row untouched: {rows:?}"
    );
    assert!(
        !root.join("backup/fixture/second").exists(),
        "queued repo must not be cloned"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn occupied_destination_is_preserved() {
    let root = temp_dir("occupied");
    let origin = make_origin(&root);
    let repo = example_repo(&origin.to_string_lossy());
    let occupied = root.join("occupied");
    fs::create_dir_all(occupied.join("example")).unwrap();
    fs::write(occupied.join("example/keep.txt"), "keep").unwrap();

    let mut options = options_for(&occupied);
    options.split_by = "none".to_string();
    let (entry, snapshots) = run(vec![repo], options);
    assert_eq!(
        entry.status(),
        "failed",
        "Existing unrelated folders are preserved"
    );
    assert_eq!(
        fs::read_to_string(occupied.join("example/keep.txt")).unwrap(),
        "keep",
        "Existing unrelated folders are preserved"
    );
    assert_eq!(
        snapshots.last().unwrap().rows[0].error,
        "The existing folder is not a matching clone."
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn verify_and_restore_round_trip() {
    use gosh_services::backup::{BackupControl, VerifyStatus, restore_backup, verify_backups};

    let root = temp_dir("verify");
    let origin = make_origin(&root.join("origin"));
    let repo = example_repo(&origin.to_string_lossy());
    let destination = root.join("backup");
    let options = options_for(&destination);
    let (entry, _snapshots) = run(vec![repo.clone()], options.clone());
    assert_eq!(entry.status(), "complete");

    let planned = plan(std::slice::from_ref(&repo), &options);
    let rows = verify_backups(&planned, &BackupControl::default(), |_| {});
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].status,
        VerifyStatus::Ok,
        "detail: {}",
        rows[0].detail
    );

    // Missing destination reports Missing, not a panic.
    let empty_options = options_for(&root.join("nowhere"));
    let planned_missing = plan(std::slice::from_ref(&repo), &empty_options);
    let rows = verify_backups(&planned_missing, &BackupControl::default(), |_| {});
    assert_eq!(rows[0].status, VerifyStatus::Missing);

    // Restore clones the backup into a fresh working copy whose
    // origin points at the real remote, not back at the backup.
    let restored = restore_backup(
        &planned[0].path,
        &root.join("restored/example"),
        Some("https://github.com/fixture/example.git"),
    )
    .unwrap();
    assert!(restored.join(".git").exists());
    assert!(restored.join("example.txt").exists());
    let origin = gosh_services::git::run_git(
        &[
            "-C",
            &restored.to_string_lossy(),
            "remote",
            "get-url",
            "origin",
        ],
        "",
    );
    assert_eq!(origin.code, 0, "origin probe: {}", origin.text);
    assert_eq!(origin.text.trim(), "https://github.com/fixture/example.git");
    // Second restore to the same target refuses to clobber.
    assert!(restore_backup(&planned[0].path, &restored, None).is_err());

    let _ = std::fs::remove_dir_all(&root);
}

/// People rewrite addresses with `url.*.insteadOf`, for a proxy or for
/// SSH. The check compared the rewritten one and called every backup wrong.
#[test]
fn verify_ignores_rewritten_addresses() {
    use gosh_services::backup::{BackupControl, VerifyStatus, verify_backups};

    let root = temp_dir("rewritten");
    let origin = make_origin(&root.join("origin"));
    let address = origin.to_string_lossy().into_owned();
    let repo = example_repo(&address);
    let options = options_for(&root.join("backups"));
    run(vec![repo.clone()], options.clone());
    let planned = plan(std::slice::from_ref(&repo), &options);
    let rewrite = "url.https://mirror.example.invalid/.insteadOf";
    git(&planned[0].path, &["config", rewrite, &address]);

    let rows = verify_backups(&planned, &BackupControl::default(), |_| {});
    assert_eq!(rows[0].status, VerifyStatus::Ok, "{}", rows[0].detail);
    std::fs::remove_dir_all(&root).ok();
}
