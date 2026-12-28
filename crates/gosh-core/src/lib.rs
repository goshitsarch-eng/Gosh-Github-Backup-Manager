//! Pure domain layer: profile format, GitHub data types, repository
//! filtering/sorting/selection rules and backup planning.
//!
//! Everything here is deterministic and testable without a window
//! or a network. The single exception is backup-path probing in
//! [`plan`] (`is_backup_dir`/`backed_up_ids`), which stats planned
//! destination folders; callers should keep it off the UI thread
//! for large accounts.

pub mod base64;
pub mod filter;
pub mod format;
pub mod plan;
pub mod profile;
pub mod types;
pub mod wildcard;
