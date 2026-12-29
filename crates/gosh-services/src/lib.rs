//! IO services. All functions are synchronous and are called on worker
//! threads owned by the application crate; long operations accept a
//! progress callback and a shared cancellation flag.
//!
//! Errors are user-presentable strings, exactly as the original
//! applications propagated them (Godot dictionaries / iced `String`
//! results). Secrets are never included in returned text or logs.

pub mod archive;
pub mod backup;
pub mod disk;
pub mod git;
pub mod github;
pub mod http;
pub mod notify;
pub mod oauth;
pub mod store;
pub mod timeutil;

/// Every service returns either a value or a user-facing error text,
/// matching the original implementations' error propagation.
pub type ServiceResult<T> = Result<T, String>;
