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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const GIT_MISSING: &str = "Install Git and ensure it is on PATH.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitOutput {
    pub code: i32,
    pub text: String,
}

/// Runs `git` with the hardening prefix described above. `token` may
/// be empty (local paths, public remotes, tests).
pub fn run_git(args: &[&str], token: &str) -> GitOutput {
    run_git_cancellable(args, token, None)
}

/// Like [`run_git_cancellable`], but scopes the auth header to the
/// host of `clone_url` instead of github.com, so GitHub Enterprise
/// remotes (see the endpoint overrides in `http`) receive
/// credentials too. Non-HTTPS URLs keep the github.com scope (the
/// header then simply never applies).
pub fn run_git_cancellable_for_url(
    args: &[&str],
    token: &str,
    clone_url: &str,
    cancel: Option<&AtomicBool>,
) -> GitOutput {
    run_git_inner(args, token, https_host(clone_url), cancel)
}

/// Sanitized `host[:port]` of an `https://` URL, for use inside a
/// git config key. Anything unusual yields github.com.
fn https_host(url: &str) -> String {
    let fallback = || "github.com".to_string();
    let Some(rest) = url.strip_prefix("https://") else {
        return fallback();
    };
    // Drop any userinfo, then take host[:port] up to the path.
    let after_userinfo = rest.rsplit('@').next().unwrap_or(rest);
    let host = after_userinfo.split('/').next().unwrap_or("");
    let valid = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'));
    if valid { host.to_string() } else { fallback() }
}

/// Like [`run_git`], but kills the child as soon as `cancel` is set,
/// so a hung network clone cannot wedge a backup (or Stop-and-quit)
/// forever — cancellation is otherwise only honoured between repos.
pub fn run_git_cancellable(args: &[&str], token: &str, cancel: Option<&AtomicBool>) -> GitOutput {
    run_git_inner(args, token, "github.com".to_string(), cancel)
}

fn run_git_inner(
    args: &[&str],
    token: &str,
    auth_host: String,
    cancel: Option<&AtomicBool>,
) -> GitOutput {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return GitOutput {
            code: -1,
            text: "Cancelled.".to_string(),
        };
    }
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
            // Transport allowlist: never let a clone URL or a hostile
            // user gitconfig reach ext::/fd::/ssh transports. Local
            // paths (file) stay allowed for fixture/test origins.
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.file.allow=always",
            // A pre-existing clone could carry hooks or an fsmonitor
            // program in its config; they would run with the auth
            // environment. Point hooks at a non-directory (no hooks
            // run) and disable fsmonitor outright.
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        // Inherited GIT_* variables from whoever launched the app
        // must not redirect the repository or inject configuration
        // above the pinned `-c` values (GIT_DIR overrides -C;
        // GIT_CONFIG_COUNT/KEY_n can re-enable transports).
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env_remove("GIT_NAMESPACE")
        .env_remove("GIT_CONFIG")
        .env_remove("GIT_CONFIG_COUNT")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !secret.is_empty() {
        command
            .arg(format!(
                "--config-env=http.https://{auth_host}/.extraHeader=GOSH_GIT_AUTH"
            ))
            .env("GOSH_GIT_AUTH", format!("Authorization: Basic {secret}"));
    }
    command.args(args);
    // Own process group (Unix) so cancellation can kill the whole
    // tree: a network-stalled git-remote-https grandchild would
    // otherwise keep the output pipes open and wedge the reader
    // join below long after the direct child died.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }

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
    let mut cancelled = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                    cancelled = true;
                    kill_tree(&mut child);
                    break child.wait();
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => break Err(e),
        }
    };
    for reader in readers {
        let _ = reader.join();
    }
    let code = if cancelled {
        -1
    } else {
        match status {
            Ok(status) => status.code().unwrap_or(-1),
            Err(_) => -1,
        }
    };

    let bytes = buffer.lock().map(|b| b.clone()).unwrap_or_default();
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if cancelled {
        text.push_str("\nCancelled.");
    }
    // Redact before tailing: cutting first could split a credential
    // across the boundary and leave a usable fragment behind.
    if !secret.is_empty() {
        text = text
            .replace(&secret, "[redacted]")
            .replace(token, "[redacted]");
    }
    text = tail_chars(&text, 4096);
    GitOutput { code, text }
}

/// Kills the child and, on Unix, its whole process group (the
/// child was spawned with `process_group(0)`, so its pid is the
/// group id). Falls back to killing just the child.
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        // No libc dependency: /bin/kill is POSIX. A negative pid
        // targets the process group.
        let pgid = format!("-{}", child.id());
        let killed = Command::new("kill")
            .args(["-TERM", &pgid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if killed {
            return;
        }
    }
    let _ = child.kill();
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
/// `Git exited with code N. <end of the trimmed output>`, at most 350
/// characters. The line about where git clones to says nothing about the
/// problem, and a line that does not fit is left out instead of cut, unless
/// it is the only one.
pub fn git_problem(output: &GitOutput) -> String {
    if output.code == 0 {
        return String::new();
    }
    let lines: Vec<&str> = output
        .text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !line.starts_with("Cloning into "))
        .collect();
    let text = lines.join("\n");
    let mut end = tail_chars(&text, 350);
    if end.len() < text.len()
        && let Some((_, whole)) = end.split_once('\n')
    {
        end = whole.to_string();
    }
    format!("Git exited with code {}. {end}", output.code)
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
    fn ext_transport_is_blocked() {
        // Unique target under the OS temp dir (a fixed `/tmp/...`
        // path is Unix-shaped and may pre-exist on Windows runners,
        // where it resolves to `\tmp\...` on the current drive).
        let target = std::env::temp_dir().join(format!(
            "gosh-ext-never-{}-{}",
            std::process::id(),
            crate::timeutil::random_hex(6)
        ));
        let target_arg = target.to_string_lossy().into_owned();
        let out = run_git(&["clone", "--", "ext::sh -c id", &target_arg], "");
        assert_ne!(out.code, 0, "ext:: transport must be refused: {}", out.text);
        // The refusal must come from the protocol allowlist, not
        // from the ext command running and failing later.
        assert!(
            out.text.contains("transport 'ext' not allowed"),
            "expected allowlist refusal, got: {}",
            out.text
        );
        assert!(!target.join(".git").exists(), "no clone may be created");
        let _ = std::fs::remove_dir_all(&target);
    }

    #[test]
    fn cancellable_honours_preset_flag_and_runs_otherwise() {
        let cancelled = AtomicBool::new(true);
        let out = run_git_cancellable(&["--version"], "", Some(&cancelled));
        assert_eq!(out.code, -1);
        assert_eq!(out.text, "Cancelled.");

        let live = AtomicBool::new(false);
        let out = run_git_cancellable(&["--version"], "", Some(&live));
        assert_eq!(out.code, 0, "got: {}", out.text);
        assert!(out.text.contains("git version"));
    }

    #[test]
    fn hooks_and_fsmonitor_are_pinned_off() {
        let hooks = run_git(&["config", "--get", "core.hooksPath"], "");
        assert_eq!(hooks.text.trim(), "/dev/null", "got: {}", hooks.text);
        let fsmonitor = run_git(&["config", "--get", "core.fsmonitor"], "");
        assert_eq!(fsmonitor.text.trim(), "false", "got: {}", fsmonitor.text);
    }

    #[test]
    fn auth_host_derivation() {
        assert_eq!(https_host("https://github.com/o/r.git"), "github.com");
        assert_eq!(
            https_host("https://ghe.example.com:8443/o/r.git"),
            "ghe.example.com:8443"
        );
        assert_eq!(
            https_host("https://user:pw@ghe.example.com/o/r"),
            "ghe.example.com"
        );
        // Non-HTTPS and malformed values keep the github.com scope.
        assert_eq!(https_host("http://ghe.example.com/o/r"), "github.com");
        assert_eq!(https_host("/tmp/origin"), "github.com");
        assert_eq!(https_host("https://evil\nhost/o/r"), "github.com");
        assert_eq!(https_host(""), "github.com");
    }

    #[test]
    fn ghe_auth_header_scopes_to_clone_host() {
        let out = run_git_cancellable_for_url(
            &[
                "config",
                "--get-urlmatch",
                "http.extraHeader",
                "https://ghe.example.com/fixture/example",
            ],
            "fixture-session",
            "https://ghe.example.com/fixture/example.git",
            None,
        );
        assert_eq!(out.code, 0, "output: {}", out.text);
        assert!(out.text.contains("Basic [redacted]"), "got: {}", out.text);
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

    #[test]
    fn a_problem_begins_with_a_whole_line() {
        let problem = |text: &str| {
            git_problem(&GitOutput {
                code: 128,
                text: text.to_string(),
            })
        };
        assert_eq!(
            problem("Cloning into '/a/very/long/folder'...\r\nfatal: not found\r\n"),
            "Git exited with code 128. fatal: not found"
        );
        let long = format!("warning: {}\nfatal: the end", "x".repeat(400));
        assert_eq!(problem(&long), "Git exited with code 128. fatal: the end");
    }
}
