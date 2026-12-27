//! System `git` invocation replicating `backup.gd::_git`:
//! credential helper disabled, HTTP redirects off, terminal prompts
//! off, and the token supplied only through a scoped
//! `http.https://github.com/.extraHeader` environment value — never
//! in argv, remote URLs, or the clone's stored config. Output is
//! tail-capped and the token (raw and base64) is redacted.
//!
//! Deviation from the Godot code, invisible to users: the auth
//! environment is set per-process instead of mutating the global
//! process environment around spawns (which raced under concurrency).

use gosh_core::base64;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

pub const GIT_MISSING: &str = "Install Git and ensure it is on PATH.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitOutput {
    pub code: i32,
    pub text: String,
}

/// Runs `git` with the hardening prefix described above. `token` may
/// be empty (local paths, public remotes, tests).
pub fn run_git(args: &[&str], token: &str) -> GitOutput {
    let secret = if token.is_empty() {
        String::new()
    } else {
        base64::encode(format!("x-access-token:{token}").as_bytes())
    };

    let mut command = Command::new("git");
    command
        .args([
            "-c",
            "credential.helper=",
            "-c",
            "http.followRedirects=false",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !secret.is_empty() {
        command
            .arg("--config-env=http.https://github.com/.extraHeader=GOSH_GIT_AUTH")
            .env("GOSH_GIT_AUTH", format!("Authorization: Basic {secret}"));
    }
    command.args(args);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            log::warn!("Could not spawn git: {e}");
            return GitOutput {
                code: -1,
                text: GIT_MISSING.to_string(),
            };
        }
    };

    // Drain both pipes concurrently into one bounded tail buffer.
    let buffer = Arc::new(Mutex::new(Vec::<u8>::new()));
    let mut readers = Vec::new();
    if let Some(out) = child.stdout.take() {
        readers.push(spawn_reader(out, Arc::clone(&buffer)));
    }
    if let Some(err) = child.stderr.take() {
        readers.push(spawn_reader(err, Arc::clone(&buffer)));
    }
    let status = child.wait();
    for reader in readers {
        let _ = reader.join();
    }
    let code = match status {
        Ok(status) => status.code().unwrap_or(-1),
        Err(_) => -1,
    };

    let bytes = buffer.lock().map(|b| b.clone()).unwrap_or_default();
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    text = tail_chars(&text, 4096);
    if !secret.is_empty() {
        text = text
            .replace(&secret, "[redacted]")
            .replace(token, "[redacted]");
    }
    GitOutput { code, text }
}

fn spawn_reader<R: Read + Send + 'static>(
    mut pipe: R,
    buffer: Arc<Mutex<Vec<u8>>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Ok(mut buf) = buffer.lock() {
                        buf.extend_from_slice(&chunk[..n]);
                        // Retain only a bounded tail; clone progress
                        // output can be many megabytes.
                        const CAP: usize = 64 * 1024;
                        if buf.len() > CAP {
                            let excess = buf.len() - CAP;
                            buf.drain(..excess);
                        }
                    }
                }
            }
        }
    })
}

/// Last `max` characters (Godot `String::right`).
fn tail_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    text.chars().skip(count - max).collect()
}

/// Empty on success, otherwise the original error format:
/// `Git exited with code N. <last 350 chars of trimmed output>`.
pub fn git_problem(output: &GitOutput) -> String {
    if output.code == 0 {
        String::new()
    } else {
        format!(
            "Git exited with code {}. {}",
            output.code,
            tail_chars(output.text.trim(), 350)
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn version_runs() {
        let out = run_git(&["--version"], "");
        assert_eq!(out.code, 0);
        assert!(out.text.contains("git version"), "got: {}", out.text);
        assert_eq!(git_problem(&out), "");
    }

    #[test]
    fn auth_header_scoped_to_github_and_redacted() {
        let token = "fixture-session";
        let hit = run_git(
            &[
                "config",
                "--get-urlmatch",
                "http.extraHeader",
                "https://github.com/fixture/example",
            ],
            token,
        );
        assert_eq!(hit.code, 0, "output: {}", hit.text);
        assert!(
            hit.text.contains("Basic [redacted]"),
            "header should be present but redacted, got: {}",
            hit.text
        );
        assert!(!hit.text.contains(token));

        let miss = run_git(
            &[
                "config",
                "--get-urlmatch",
                "http.extraHeader",
                "https://example.invalid/fixture/example",
            ],
            token,
        );
        assert!(
            !miss.text.contains("Basic"),
            "auth must not leak to other hosts, got: {}",
            miss.text
        );
    }

    #[test]
    fn problem_format() {
        let out = GitOutput {
            code: 128,
            text: format!("{}tail-end", "x".repeat(500)),
        };
        let problem = git_problem(&out);
        assert!(problem.starts_with("Git exited with code 128. "));
        assert!(problem.ends_with("tail-end"));
        assert_eq!(
            problem.chars().count(),
            "Git exited with code 128. ".len() + 350
        );
    }
}
