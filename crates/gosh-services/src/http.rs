//! HTTP layer replicating `desktop/github.gd::request_json`:
//! 30 s timeout, no redirects, GitHub headers scoped to the API root,
//! `HTTPS_PROXY` support for plain `http://host[:port]` without
//! credentials, and the original user-facing error texts.

use crate::ServiceResult;
use serde_json::Value;
use std::io::Read;
use std::time::Duration;
use ureq::{Agent, Proxy};

/// Hard cap on one API response body. A hostile or compromised
/// endpoint must not be able to exhaust memory inside the 30 s
/// timeout window; the largest legitimate response (a page of 100
/// repositories) is far below this.
const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;

pub const DEFAULT_API_ROOT: &str = "https://api.github.com";
pub const DEFAULT_DEVICE_ROOT: &str = "https://github.com";
pub const USER_AGENT: &str = "Gosh-GitHub-Backup-Manager";

/// A GitHub HTTP client bound to one token and endpoint pair.
/// Cheap to clone (the underlying agent is reference-counted).
#[derive(Clone)]
pub struct GitHubClient {
    agent: Agent,
    pub api_root: String,
    pub device_root: String,
    token: String,
}

impl GitHubClient {
    pub fn new(token: &str) -> Self {
        Self::with_roots(token, DEFAULT_API_ROOT, DEFAULT_DEVICE_ROOT)
    }

    /// Production constructor used by the app. Honors
    /// `GOSH_GITHUB_API_ROOT` / `GOSH_GITHUB_DEVICE_ROOT` overrides so
    /// the GUI can be exercised against the loopback test fixture
    /// (the Godot suite rewired its roots the same way) and so
    /// GitHub Enterprise endpoints can be pointed at explicitly.
    /// Unset variables keep the github.com defaults.
    pub fn from_env(token: &str) -> Self {
        let (api_root, device_root) = roots_from_lookup(|key| std::env::var(key).ok());
        Self::with_roots(token, &api_root, &device_root)
    }

    /// Test/fixture constructor: the original test suite reassigns
    /// `hub.api_root`/`hub.device_root` to a loopback server.
    /// Unlike [`Self::from_env`], roots are trusted unchecked (the
    /// token is sent to `api_root`), so production code must not
    /// pass user-controlled roots here.
    pub fn with_roots(token: &str, api_root: &str, device_root: &str) -> Self {
        // ureq is built with `rustls-no-provider`; HTTPS only works
        // because feature unification gives rustls a default crypto
        // provider. Install ring explicitly so that does not depend
        // on unification (an aws-lc-rs provider appearing in the
        // tree would otherwise panic the first real login).
        static PROVIDER: std::sync::Once = std::sync::Once::new();
        PROVIDER.call_once(|| {
            // ring is this workspace's deliberate provider choice
            // (see the workspace manifest); rustls deprecates it
            // only to steer new users to post-quantum-capable
            // aws-lc-rs, which would be a second toolchain here.
            #[allow(deprecated)]
            let provider = rustls::crypto::ring::default_provider();
            let _ = provider.install_default();
        });
        Self {
            agent: build_agent(),
            api_root: api_root.trim_end_matches('/').to_string(),
            device_root: device_root.trim_end_matches('/').to_string(),
            token: token.to_string(),
        }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// GET (no form) or POST form-encoded, returning the parsed JSON
    /// body. Mirrors `request_json`'s result contract:
    /// - transport failure → `Connection to GitHub failed.`
    /// - non-2xx → `GitHub returned HTTP <code>. <message>`
    /// - 2xx with unparseable body → `GitHub returned an unreadable response.`
    pub fn request_json(&self, url: &str, form: Option<&[(&str, &str)]>) -> ServiceResult<Value> {
        let is_api = url.starts_with(&format!("{}/", self.api_root));
        macro_rules! add_headers {
            ($request:expr) => {{
                let request = $request
                    .header("User-Agent", USER_AGENT)
                    .header("Accept", "application/json");
                if is_api {
                    request
                        .header("Authorization", &format!("Bearer {}", self.token))
                        .header("X-GitHub-Api-Version", "2022-11-28")
                } else {
                    request
                }
            }};
        }
        let mut response = match form {
            Some(fields) => add_headers!(self.agent.post(url)).send_form(fields.iter().copied()),
            None => add_headers!(self.agent.get(url)).call(),
        }
        .map_err(|e| {
            log::warn!("GitHub request failed: {e}");
            "Connection to GitHub failed.".to_string()
        })?;

        let status = response.status().as_u16();
        let mut body = String::new();
        response
            .body_mut()
            .as_reader()
            .take(MAX_BODY_BYTES + 1)
            .read_to_string(&mut body)
            .map_err(|_| "Connection to GitHub failed.".to_string())?;
        if body.len() as u64 > MAX_BODY_BYTES {
            return Err("GitHub returned an unreadable response.".to_string());
        }
        let parsed: Option<Value> = serde_json::from_str(&body).ok();
        if !(200..300).contains(&status) {
            let message = parsed
                .as_ref()
                .and_then(|v| v.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("");
            return Err(format!("GitHub returned HTTP {status}. {message}"));
        }
        parsed.ok_or_else(|| "GitHub returned an unreadable response.".to_string())
    }
}

fn build_agent() -> Agent {
    let mut config = Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(30)));
    if let Some(proxy) = proxy_from_env() {
        config = config.proxy(Some(proxy));
    } else {
        // Spell it out: no proxy (also disables ureq's broader
        // environment handling so behaviour matches the original).
        config = config.proxy(None);
    }
    config.build().into()
}

/// Godot parity: only `HTTPS_PROXY`/`https_proxy` of the form
/// `http://host` or `http://host:port` without credentials is used;
/// anything else is ignored (direct connection).
fn proxy_from_env() -> Option<Proxy> {
    let raw = std::env::var("HTTPS_PROXY")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("https_proxy").ok())?;
    parse_proxy(&raw)
}

fn parse_proxy(raw: &str) -> Option<Proxy> {
    let addr = raw.strip_prefix("http://")?.trim_end_matches('/');
    if addr.contains('@') || addr.is_empty() {
        return None;
    }
    let (host, port) = match addr.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (addr, 80),
    };
    Proxy::new(&format!("http://{host}:{port}")).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn client_construction_installs_tls_provider() {
        let _client = GitHubClient::new("");
        assert!(
            rustls::crypto::CryptoProvider::get_default().is_some(),
            "HTTPS needs an explicitly installed ring provider"
        );
    }

    #[test]
    fn proxy_parsing_matches_godot() {
        assert!(parse_proxy("http://127.0.0.1:8080").is_some());
        assert!(parse_proxy("http://127.0.0.1").is_some());
        assert!(parse_proxy("http://127.0.0.1:8080/").is_some());
        assert!(
            parse_proxy("http://user:pass@127.0.0.1:8080").is_none(),
            "credentialed proxies are ignored"
        );
        assert!(
            parse_proxy("https://127.0.0.1:8080").is_none(),
            "non-http proxies are ignored"
        );
        assert!(parse_proxy("").is_none());
        assert!(parse_proxy("http://").is_none());
    }
}

/// An override root is trusted with the bearer token, so only
/// `https://` endpoints and loopback `http://` fixtures are honored;
/// anything else falls back to the github.com default.
fn root_allowed(value: &str) -> bool {
    if value.starts_with("https://") {
        return true;
    }
    let Some(rest) = value.strip_prefix("http://") else {
        return false;
    };
    // A bracketed IPv6 host contains ':' itself, so it must be
    // taken up to the closing bracket instead of split on ':'.
    let host = if let Some(bracketed) = rest.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or("")
    } else {
        rest.split([':', '/']).next().unwrap_or("")
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn roots_from_lookup(get: impl Fn(&str) -> Option<String>) -> (String, String) {
    let pick = |key: &str, default: &str| {
        get(key)
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty() && root_allowed(value))
            .unwrap_or_else(|| default.to_string())
    };
    (
        pick("GOSH_GITHUB_API_ROOT", DEFAULT_API_ROOT),
        pick("GOSH_GITHUB_DEVICE_ROOT", DEFAULT_DEVICE_ROOT),
    )
}

#[cfg(test)]
mod roots_tests {
    use super::roots_from_lookup;

    #[test]
    fn defaults_without_env() {
        let (api, device) = roots_from_lookup(|_| None);
        assert_eq!(api, "https://api.github.com");
        assert_eq!(device, "https://github.com");
    }

    #[test]
    fn overrides_are_trimmed() {
        let (api, device) = roots_from_lookup(|key| match key {
            "GOSH_GITHUB_API_ROOT" => Some(" http://127.0.0.1:18080/ ".to_string()),
            _ => Some(String::new()),
        });
        assert_eq!(api, "http://127.0.0.1:18080");
        assert_eq!(device, "https://github.com");
    }

    #[test]
    fn ipv6_loopback_override_is_honored() {
        let (api, _) = roots_from_lookup(|key| match key {
            "GOSH_GITHUB_API_ROOT" => Some("http://[::1]:18080".to_string()),
            _ => None,
        });
        assert_eq!(api, "http://[::1]:18080");
    }

    #[test]
    fn plaintext_remote_override_is_refused() {
        let (api, device) = roots_from_lookup(|key| match key {
            "GOSH_GITHUB_API_ROOT" => Some("http://evil.invalid".to_string()),
            _ => Some("https://ghe.example.com".to_string()),
        });
        assert_eq!(api, "https://api.github.com");
        assert_eq!(device, "https://ghe.example.com");
    }
}
