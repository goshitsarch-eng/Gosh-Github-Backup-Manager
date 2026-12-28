//! GitHub OAuth Device Flow steps (single calls; the polling loop,
//! countdown and cancellation live in the app crate), replicating
//! `main.gd::_oauth` branching and error texts.

use crate::ServiceResult;
use crate::http::GitHubClient;
use serde_json::Value;

pub const GITHUB_CLIENT_ID: &str = "Ov23liGgLL9AjIdQnRFt";
pub const OAUTH_SCOPE: &str = "repo,read:user,read:org";

#[derive(Clone, PartialEq, Eq)]
pub struct DeviceCode {
    pub user_code: String,
    pub device_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

// Manual Debug: device_code is a credential and must never reach logs.
impl std::fmt::Debug for DeviceCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceCode")
            .field("user_code", &self.user_code)
            .field("device_code", &"[redacted]")
            .field("verification_uri", &self.verification_uri)
            .field("expires_in", &self.expires_in)
            .field("interval", &self.interval)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum PollOutcome {
    Token(String),
    Pending,
    SlowDown,
}

// Manual Debug: the token payload must never reach logs.
impl std::fmt::Debug for PollOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Token(_) => write!(f, "Token([redacted])"),
            Self::Pending => write!(f, "Pending"),
            Self::SlowDown => write!(f, "SlowDown"),
        }
    }
}

pub fn request_device_code(client: &GitHubClient) -> ServiceResult<DeviceCode> {
    let url = format!("{}/login/device/code", client.device_root);
    let value = client
        .request_json(
            &url,
            Some(&[("client_id", GITHUB_CLIENT_ID), ("scope", OAUTH_SCOPE)]),
        )
        .map_err(|error| {
            // Godot falls back to a generic message only when no
            // specific error exists; request_json always has one.
            if error.is_empty() {
                "Device authorization failed.".to_string()
            } else {
                error
            }
        })?;
    let get_str = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let get_u64 = |key: &str| {
        value
            .get(key)
            .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|n| n as u64)))
    };
    match (
        get_str("user_code"),
        get_str("device_code"),
        get_u64("expires_in"),
    ) {
        // Clamp server-supplied timings to sane ranges: an
        // unbounded interval would never poll, a zero expiry is
        // already dead, and empty codes cannot authorize anything.
        (Some(user_code), Some(device_code), Some(expires_in))
            if !user_code.is_empty() && !device_code.is_empty() && expires_in > 0 =>
        {
            Ok(DeviceCode {
                user_code,
                device_code,
                verification_uri: get_str("verification_uri")
                    .unwrap_or_else(|| "https://github.com/login/device".to_string()),
                expires_in: expires_in.min(3600),
                interval: get_u64("interval").unwrap_or(5).clamp(1, 60),
            })
        }
        _ => Err("Device authorization failed.".to_string()),
    }
}

pub fn poll_for_token(client: &GitHubClient, device_code: &str) -> ServiceResult<PollOutcome> {
    let url = format!("{}/login/oauth/access_token", client.device_root);
    let value = client.request_json(
        &url,
        Some(&[
            ("client_id", GITHUB_CLIENT_ID),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ]),
    )?;
    if !value.is_object() {
        return Err("Unexpected response during device sign-in.".to_string());
    }
    if let Some(token) = value
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
    {
        return Ok(PollOutcome::Token(token.to_string()));
    }
    match value.get("error").and_then(Value::as_str) {
        Some("authorization_pending") => Ok(PollOutcome::Pending),
        Some("slow_down") => Ok(PollOutcome::SlowDown),
        _ => Err(value
            .get("error_description")
            .and_then(Value::as_str)
            .unwrap_or("Device authorization ended.")
            .chars()
            .take(350)
            .collect()),
    }
}
