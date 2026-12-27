//! Pure domain layer: profile format, GitHub data types, repository
//! filtering/sorting/selection rules and backup planning.
//!
//! Everything in this crate is deterministic and testable without a
//! window, a network, or a filesystem.

pub mod base64;
pub mod filter;
pub mod format;
pub mod plan;
pub mod profile;
pub mod types;
pub mod wildcard;
