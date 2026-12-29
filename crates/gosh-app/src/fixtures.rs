//! Invented accounts, a GitHub on this computer, and folders that go
//! away again. For tests and for the pictures of the documentation.

use crate::model::Connect;
use gosh_services::http::GitHubClient;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// The only token that the server here accepts.
pub const TOKEN: &str = "fixture-session";
pub const LOGIN: &str = "mara-ellery";

/// A new, empty folder that is removed at the end.
pub struct TempFolder(PathBuf);

impl TempFolder {
    pub fn new(name: &str) -> Self {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let name = format!("gosh-app-{name}-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::remove_dir_all(&path).ok();
        std::fs::create_dir_all(&path).ok();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// One repository as GitHub describes it.
#[allow(clippy::too_many_arguments)]
pub fn repo(
    id: i64,
    owner: &str,
    name: &str,
    language: Option<&str>,
    stars: u32,
    kib: u64,
    pushed: &str,
    description: &str,
) -> Value {
    json!({
        "id": id,
        "name": name,
        "full_name": format!("{owner}/{name}"),
        "owner": {"login": owner, "id": 1, "type": "User"},
        "description": description,
        "private": false,
        "fork": false,
        "archived": false,
        "html_url": format!("https://github.com/{owner}/{name}"),
        "clone_url": format!("https://github.com/{owner}/{name}.git"),
        "language": language,
        "stargazers_count": stars,
        "forks_count": stars / 9,
        "size": kib,
        "default_branch": "main",
        "created_at": "2023-03-14T09:20:00Z",
        "updated_at": pushed,
        "pushed_at": pushed,
        "topics": [],
        "license": {"key": "mit", "name": "MIT License", "spdx_id": "MIT"},
    })
}

/// Changes a field of a repository.
pub fn with(mut repo: Value, key: &str, value: impl Into<Value>) -> Value {
    if let Some(map) = repo.as_object_mut() {
        map.insert(key.to_string(), value.into());
    }
    repo
}

/// Answers like GitHub, on a free port of this computer.
pub struct GitHub {
    root: String,
    /// The tests change the answers and look at the questions.
    #[cfg(test)]
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    repos: Vec<Value>,
    events: Vec<Value>,
    /// The answers to the questions whether the code was typed.
    polls: VecDeque<Value>,
    /// How long a device code is good for.
    lifetime: u64,
    requests: Vec<String>,
    broken: bool,
}

impl GitHub {
    pub fn start(repos: Vec<Value>, events: Vec<Value>) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let root = format!("http://{}", listener.local_addr()?);
        let state = Arc::new(Mutex::new(State {
            repos,
            events,
            lifetime: 900,
            ..State::default()
        }));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || answer(stream, &shared).ok());
            }
        });
        Ok(Self {
            root,
            #[cfg(test)]
            state,
        })
    }

    pub fn connect(&self) -> Connect {
        let root = self.root.clone();
        Arc::new(move |token| GitHubClient::with_roots(token, &root, &root))
    }
}

#[cfg(test)]
impl GitHub {
    fn change<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        change(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn poll_answers(&self, answers: impl IntoIterator<Item = Value>) {
        self.change(|state| state.polls = answers.into_iter().collect());
    }

    pub fn code_lifetime(&self, seconds: u64) {
        self.change(|state| state.lifetime = seconds);
    }

    pub fn set_repos(&self, repos: Vec<Value>) {
        self.change(|state| state.repos = repos);
    }

    /// From now on every question ends with an error of the server.
    pub fn set_broken(&self, broken: bool) {
        self.change(|state| state.broken = broken);
    }

    /// The paths that were asked for.
    pub fn requests(&self) -> Vec<String> {
        self.change(|state| state.requests.clone())
    }
}

fn answer(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
    let (mut length, mut token) = (0usize, String::new());
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap_or(0),
            "authorization" => {
                token = value.trim().trim_start_matches("Bearer ").to_string();
            }
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;

    let (status, reply) = {
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        state.requests.push(path.clone());
        reply(&path, &token, &mut state)
    };
    let text = reply.to_string();
    write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )?;
    stream.flush()
}

fn reply(path: &str, token: &str, state: &mut State) -> (u16, Value) {
    if state.broken {
        return (500, json!({"message": "Server error"}));
    }
    match path {
        "/login/device/code" => {
            let reply = json!({
                "user_code": "WDJB-MJHT",
                "device_code": "device-fixture",
                "verification_uri": "https://github.com/login/device",
                "expires_in": state.lifetime,
                "interval": 5,
            });
            return (200, reply);
        }
        "/login/oauth/access_token" => {
            let pending = json!({"error": "authorization_pending"});
            return (200, state.polls.pop_front().unwrap_or(pending));
        }
        _ => {}
    }
    if token != TOKEN {
        return (401, json!({"message": "Bad credentials"}));
    }
    let page: usize = path
        .split(['?', '&'])
        .find_map(|part| part.strip_prefix("page="))
        .and_then(|page| page.parse().ok())
        .unwrap_or(1);
    match path.split('?').next().unwrap_or(path) {
        "/user" => (200, json!({"login": LOGIN, "id": 7, "name": "Mara Ellery"})),
        "/user/repos" => {
            let repos = state.repos.iter().skip((page - 1) * 100).take(100);
            (200, Value::Array(repos.cloned().collect()))
        }
        "/user/orgs" => (200, json!([])),
        path if path.ends_with("/events") => (200, Value::Array(state.events.clone())),
        _ => (404, json!({"message": "Not Found"})),
    }
}

/// The invented account of the pictures in the documentation.
#[cfg(feature = "capture")]
pub mod demo {
    use super::{LOGIN, repo, with};
    use serde_json::{Value, json};

    const ORG: &str = "ellery-labs";

    /// Name, language, stars, KiB, days since the last push, what it is,
    /// topics, and whether it is private, a fork or archived.
    type Line = (
        &'static str,
        Option<&'static str>,
        u32,
        u64,
        i64,
        &'static str,
        &'static [&'static str],
        &'static str,
    );

    const OWN: &[Line] = &[
        (
            "tidemark",
            Some("Rust"),
            1284,
            18_432,
            1,
            "A small, fast bookmark manager for the terminal.",
            &["cli", "bookmarks", "tui"],
            "",
        ),
        (
            "paperlane",
            Some("TypeScript"),
            642,
            48_220,
            2,
            "Turns a folder of Markdown files into a printable book.",
            &["markdown", "pdf"],
            "",
        ),
        (
            "field-notes",
            Some("Markdown"),
            38,
            2_310,
            4,
            "Notes about birds, weather and walks along the coast.",
            &["notes"],
            "",
        ),
        (
            "lantern",
            Some("Go"),
            417,
            9_876,
            6,
            "Finds devices on the local network and names them.",
            &["network", "discovery"],
            "",
        ),
        (
            "orchard-sim",
            Some("Python"),
            96,
            22_104,
            9,
            "Simulates how an apple orchard grows over fifty years.",
            &["simulation"],
            "",
        ),
        (
            "dotfiles",
            Some("Shell"),
            12,
            340,
            3,
            "My shell, editor and window manager.",
            &["dotfiles"],
            "",
        ),
        (
            "quiet-hours",
            Some("Kotlin"),
            203,
            31_002,
            21,
            "Keeps the phone silent while you read.",
            &["android"],
            "",
        ),
        (
            "inkwell",
            Some("Rust"),
            871,
            14_550,
            12,
            "A plain text editor that never opens a dialog.",
            &["editor", "gpu"],
            "",
        ),
        (
            "recipes",
            None,
            7,
            1_120,
            34,
            "Bread, soup and everything between.",
            &[],
            "private",
        ),
        (
            "tax-2025",
            Some("Python"),
            0,
            890,
            210,
            "Scripts for the yearly paperwork.",
            &[],
            "private",
        ),
        (
            "home-lab",
            Some("HCL"),
            24,
            4_410,
            5,
            "Everything that runs in the cupboard.",
            &["terraform", "homelab"],
            "private",
        ),
        (
            "gpx-tools",
            Some("Rust"),
            155,
            6_204,
            48,
            "Cuts, joins and cleans GPX tracks.",
            &["gpx", "maps"],
            "",
        ),
        (
            "old-blog",
            Some("HTML"),
            3,
            61_300,
            1420,
            "The blog from 2014 to 2019.",
            &[],
            "archived",
        ),
        (
            "linefinder",
            Some("Rust"),
            0,
            21_900,
            260,
            "Finds lines in large folders of text.",
            &[],
            "fork",
        ),
        (
            "tidemark-themes",
            Some("CSS"),
            61,
            780,
            15,
            "Color themes for Tidemark.",
            &["themes"],
            "",
        ),
        (
            "chess-clock",
            Some("Swift"),
            49,
            3_350,
            95,
            "Two buttons, two clocks, nothing else.",
            &["ios"],
            "",
        ),
        (
            "wasm-playground",
            Some("Rust"),
            18,
            7_700,
            130,
            "Experiments that run in a browser tab.",
            &["wasm"],
            "",
        ),
        (
            "advent-of-code",
            Some("Haskell"),
            9,
            410,
            27,
            "One puzzle a day until the 25th.",
            &[],
            "",
        ),
    ];

    const TEAM: &[Line] = &[
        (
            "harbor-api",
            Some("Go"),
            88,
            27_450,
            1,
            "The service behind the harbor timetable.",
            &["api", "postgres"],
            "private",
        ),
        (
            "harbor-web",
            Some("TypeScript"),
            41,
            52_300,
            1,
            "The timetable for passengers.",
            &["web"],
            "private",
        ),
        (
            "harbor-infra",
            Some("HCL"),
            0,
            3_020,
            7,
            "How the harbor services are deployed.",
            &["terraform"],
            "private",
        ),
        (
            "design-tokens",
            Some("CSS"),
            19,
            1_250,
            18,
            "Colors, type and spacing for all of our pages.",
            &["design"],
            "",
        ),
        (
            "signal-board",
            Some("C"),
            230,
            11_800,
            40,
            "Firmware for the departure board on pier 3.",
            &["embedded"],
            "",
        ),
        (
            "tide-tables",
            Some("Python"),
            312,
            144_000,
            11,
            "Tide predictions for 1,200 harbors.",
            &["data", "ocean"],
            "",
        ),
        (
            "mobile-legacy",
            Some("Java"),
            4,
            73_100,
            980,
            "The first app. Not developed any more.",
            &[],
            "archived",
        ),
        (
            "handbook",
            Some("Markdown"),
            15,
            5_640,
            2,
            "How we work, written down.",
            &["docs"],
            "private",
        ),
        (
            "release-bot",
            Some("JavaScript"),
            27,
            2_040,
            63,
            "Writes release notes from pull requests.",
            &["automation"],
            "",
        ),
        (
            "load-tests",
            Some("JavaScript"),
            0,
            990,
            88,
            "Ten thousand passengers at once.",
            &[],
            "",
        ),
    ];

    fn date(days_ago: i64) -> String {
        let then = time::OffsetDateTime::now_utc() - time::Duration::days(days_ago);
        let text = then.format(&time::format_description::well_known::Rfc3339);
        text.unwrap_or_default()
    }

    pub fn repos() -> Vec<Value> {
        let all = OWN
            .iter()
            .map(|line| (LOGIN, line))
            .chain(TEAM.iter().map(|line| (ORG, line)));
        all.zip(1i64..)
            .map(|((owner, line), id)| {
                let (name, language, stars, kib, days, text, topics, kind) = *line;
                let made = repo(id, owner, name, language, stars, kib, &date(days), text);
                let made = with(made, "topics", json!(topics));
                match kind {
                    "private" => with(made, "private", true),
                    "archived" => with(made, "archived", true),
                    "fork" => with(made, "fork", true),
                    _ => made,
                }
            })
            .collect()
    }

    pub fn events() -> Vec<Value> {
        let events = [
            ("PushEvent", "ellery-labs/harbor-api", 1),
            ("PullRequestEvent", "ellery-labs/harbor-web", 1),
            ("PushEvent", "mara-ellery/tidemark", 1),
            ("ReleaseEvent", "mara-ellery/paperlane", 2),
            ("IssueCommentEvent", "mara-ellery/inkwell", 3),
            ("WatchEvent", "open-waters/tide-atlas", 5),
        ];
        let events = events.into_iter().enumerate();
        events
            .map(|(id, (kind, name, days))| {
                json!({
                    "id": id.to_string(),
                    "type": kind,
                    "actor": {"login": LOGIN},
                    "repo": {"id": 0, "name": name},
                    "payload": {},
                    "created_at": date(days),
                })
            })
            .collect()
    }

    /// Backups of the weeks before, newest first.
    pub fn history(folder: &str) -> Vec<gosh_core::profile::HistoryEntry> {
        let runs: [(i64, i64, i64, &str, &[&str]); 7] = [
            (7, 26, 184_300, "complete", &[]),
            (14, 26, 201_750, "partial", &["ellery-labs/tide-tables"]),
            (21, 25, 176_020, "complete", &[]),
            (28, 25, 612_400, "complete", &[]),
            (33, 4, 9_400, "cancelled", &[]),
            (35, 24, 188_900, "complete", &[]),
            (42, 24, 1_935_000, "complete", &[]),
        ];
        let options = gosh_core::profile::BackupOptions::default().to_stored();
        runs.into_iter()
            .map(|(days, repos, millis, status, failed)| {
                gosh_core::profile::HistoryEntry::new(
                    format!("run-{days:04}"),
                    date(days),
                    repos,
                    0,
                    millis,
                    folder.to_string(),
                    status,
                    failed.iter().map(ToString::to_string).collect(),
                    &options,
                )
            })
            .collect()
    }
}
