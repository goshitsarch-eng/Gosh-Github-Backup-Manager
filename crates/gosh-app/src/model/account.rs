//! Signing in with a token or a device code, and signing out.

use super::{Level, Model, ModelEvent, Note, guarded};
use gosh_core::filter::RepoQuery;
use gosh_services::ServiceResult;
use gosh_services::backup::EngineSnapshot;
use gosh_services::github::{Account, fetch_account};
use gosh_services::oauth::{DeviceCode, PollOutcome, poll_for_token, request_device_code};
use gosh_services::timeutil::now_unix_millis;
use goshui::kit::{AppContext as _, Context};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const NO_CONNECTION: &str = "Connection to GitHub failed.";

#[derive(Debug, Clone)]
pub struct DeviceSession {
    pub code: DeviceCode,
    deadline_millis: i64,
}

impl DeviceSession {
    /// "Expires in 14:59"
    pub fn expiry(&self) -> String {
        gosh_core::format::expiry_text(self.deadline_millis - now_unix_millis())
    }
}

#[derive(Debug, Clone, Default)]
pub enum SignIn {
    #[default]
    Idle,
    /// GitHub is asked for a device code.
    RequestingCode,
    /// People type the code into GitHub's page.
    WaitingForPerson(DeviceSession),
    /// The account and its repositories are on the way.
    Loading,
}

impl Model {
    pub fn is_signing_in(&self) -> bool {
        !matches!(self.sign_in, SignIn::Idle)
    }

    pub fn login(&self) -> Option<&str> {
        self.account
            .as_ref()
            .map(|account| account.user.login.as_str())
    }

    /// Ends whatever the last attempt still does.
    fn stop_sign_in(&mut self) {
        self.sign_in_cancel.store(true, Ordering::Relaxed);
        self.sign_in_cancel = Arc::new(AtomicBool::new(false));
        self.sign_in_task = None;
        self.countdown = None;
        self.sign_in = SignIn::Idle;
    }

    pub fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        self.stop_sign_in();
        self.sign_in_error = None;
        cx.notify();
    }

    pub fn sign_in_with(&mut self, token: &str, cx: &mut Context<Self>) {
        let token = token.trim().to_string();
        if token.is_empty() || self.is_signing_in() {
            return;
        }
        self.stop_sign_in();
        self.sign_in = SignIn::Loading;
        self.sign_in_error = None;
        let (connect, cancel) = (Arc::clone(&self.connect), Arc::clone(&self.sign_in_cancel));
        let secret = token.clone();
        let load = cx.background_spawn(async move {
            guarded(|| fetch_account(&connect(&secret), &cancel))
                .unwrap_or_else(|| Err(NO_CONNECTION.to_string()))
        });
        self.sign_in_task = Some(cx.spawn(async move |this, cx| {
            let result = load.await;
            this.update(cx, |this, cx| this.account_loaded(token, result, cx))
                .ok();
        }));
        cx.notify();
    }

    pub fn refresh_account(&mut self, cx: &mut Context<Self>) {
        let token = self.token.clone();
        self.sign_in_with(&token, cx);
    }

    fn account_loaded(
        &mut self,
        token: String,
        result: ServiceResult<Account>,
        cx: &mut Context<Self>,
    ) {
        self.sign_in = SignIn::Idle;
        let mut account = match result {
            Ok(account) => account,
            Err(error) => {
                if self.account.is_some() {
                    // A refresh failed. What was loaded before stays.
                    let note = Note::new(Level::Error, "account", "Your account was not refreshed")
                        .text(error);
                    self.note(note, cx);
                } else {
                    self.token.clear();
                    self.sign_in_error = Some(error);
                    cx.emit(ModelEvent::SignInFailed);
                }
                cx.notify();
                return;
            }
        };
        let first = self.account.is_none();
        if let Some(previous) = &self.account {
            account.inherit_unavailable_from(previous);
        }
        let live: HashSet<i64> = account.repos.iter().map(|repo| repo.id).collect();
        self.selected.retain(|id| live.contains(id));
        let warnings = account.warnings.join("\n");
        self.owners = gosh_core::filter::owners(&account.repos);
        self.languages = gosh_core::filter::languages(&account.repos);
        self.account = Some(Arc::new(account));
        self.token.clone_from(&token);
        if self.profile.token() != Some(token.as_str()) {
            self.profile.set_token(Some(token));
            self.save(cx);
        }
        self.refilter();
        self.scan_coverage(cx);
        self.replan(cx);
        if !warnings.is_empty() {
            let note = Note::new(Level::Warning, "account", "Some of your account is missing")
                .text(warnings);
            self.note(note, cx);
        }
        if first {
            cx.emit(ModelEvent::SignedIn);
        }
        cx.notify();
    }

    pub fn start_device_sign_in(&mut self, cx: &mut Context<Self>) {
        if self.is_signing_in() {
            return;
        }
        self.stop_sign_in();
        self.sign_in = SignIn::RequestingCode;
        self.sign_in_error = None;
        let connect = Arc::clone(&self.connect);
        self.sign_in_task = Some(cx.spawn(async move |this, cx| {
            let ask = Arc::clone(&connect);
            let code = cx
                .background_spawn(async move {
                    guarded(|| request_device_code(&ask("")))
                        .unwrap_or_else(|| Err("Device authorization failed.".to_string()))
                })
                .await;
            let code = match code {
                Ok(code) => code,
                Err(error) => {
                    this.update(cx, |this, cx| this.device_failed(error, cx))
                        .ok();
                    return;
                }
            };
            let lifetime = i64::try_from(code.expires_in).unwrap_or(i64::MAX);
            let deadline = now_unix_millis().saturating_add(lifetime.saturating_mul(1000));
            let mut interval = code.interval.max(1);
            let device_code = code.device_code.clone();
            let shown = this.update(cx, |this, cx| {
                this.sign_in = SignIn::WaitingForPerson(DeviceSession {
                    code,
                    deadline_millis: deadline,
                });
                this.count_down(cx);
                cx.notify();
            });
            if shown.is_err() {
                return;
            }
            let error = loop {
                cx.background_executor()
                    .timer(Duration::from_secs(interval))
                    .await;
                if now_unix_millis() >= deadline {
                    break "Device code expired. Request a new code.".to_string();
                }
                let (ask, device_code) = (Arc::clone(&connect), device_code.clone());
                let outcome = cx
                    .background_spawn(async move {
                        guarded(|| poll_for_token(&ask(""), &device_code))
                            .unwrap_or_else(|| Err(NO_CONNECTION.to_string()))
                    })
                    .await;
                match outcome {
                    Ok(PollOutcome::Token(token)) => {
                        this.update(cx, |this, cx| {
                            this.sign_in = SignIn::Idle;
                            this.sign_in_with(&token, cx);
                        })
                        .ok();
                        return;
                    }
                    Ok(PollOutcome::Pending) => {}
                    Ok(PollOutcome::SlowDown) => interval += 5,
                    Err(error) => break error,
                }
            };
            this.update(cx, |this, cx| this.device_failed(error, cx))
                .ok();
        }));
        cx.notify();
    }

    /// Draws the remaining time once a second while a code is shown.
    fn count_down(&mut self, cx: &mut Context<Self>) {
        self.countdown = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }));
    }

    fn device_failed(&mut self, reason: String, cx: &mut Context<Self>) {
        self.sign_in = SignIn::Idle;
        self.countdown = None;
        self.sign_in_error = Some(reason);
        cx.notify();
    }

    /// Removes the saved token and everything that came with it.
    /// Settings, presets, the history and the backups stay.
    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        let previous = self.profile.token().map(str::to_string);
        self.profile.set_token(None);
        self.version += 1;
        // At once and not later: people have to know when the token is
        // still on the disk.
        if self.save_now().is_err() {
            self.profile.set_token(previous);
            let note = Note::new(Level::Error, "account", "Could not remove the saved token.")
                .text("You are still signed in.");
            self.note(note, cx);
            return;
        }
        self.stop_sign_in();
        self.sign_in_error = None;
        self.token.clear();
        self.account = None;
        self.owners = Vec::new();
        self.languages = Vec::new();
        self.selected = HashSet::new();
        self.shown = HashSet::new();
        self.backed_up = HashSet::new();
        self.coverage_task = None;
        self.plan = None;
        self.plan_task = None;
        self.run = EngineSnapshot::default();
        self.verify_rows = Vec::new();
        self.verify_total = 0;
        self.filter_preset = None;
        self.backup_preset = None;
        self.schedule_problem = None;
        // The order stays, the filter goes.
        self.query = RepoQuery {
            sort: self.query.sort,
            descending: self.query.descending,
            ..RepoQuery::default()
        };
        cx.emit(ModelEvent::SignedOut);
        cx.notify();
    }

    pub(super) fn secret(&self) -> String {
        self.token.clone()
    }
}
