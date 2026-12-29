//! Best-effort notification of the system when a backup finishes.
//!
//! Implemented with the platform's standard command-line notifier and
//! no dependencies; every failure is silent (debug-logged) because a
//! missing notifier must never affect a backup. On Windows, which has
//! no such program, the application asks the system itself.

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::{Command, Stdio};

#[cfg(target_os = "linux")]
pub fn send(title: &str, body: &str) {
    run(Command::new("notify-send").arg(title).arg(body));
}

#[cfg(target_os = "macos")]
pub fn send(title: &str, body: &str) {
    let script = format!(
        "display notification \"{}\" with title \"{}\"",
        body.replace('\\', "\\\\").replace('"', "\\\""),
        title.replace('\\', "\\\\").replace('"', "\\\"")
    );
    run(Command::new("osascript").args(["-e", &script]));
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn send(_title: &str, _body: &str) {}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run(command: &mut Command) {
    match command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            // Reap in the background to avoid a zombie, with a
            // deadline: a notifier wedged on a dead session bus must
            // not park a thread (and child) forever.
            std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) | Err(_) => break,
                        Ok(None) if std::time::Instant::now() >= deadline => {
                            let _ = child.kill();
                            let _ = child.wait();
                            break;
                        }
                        Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
                    }
                }
            });
        }
        Err(e) => log::debug!("Notification not sent: {e}"),
    }
}
