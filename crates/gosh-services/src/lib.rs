//! IO services. All functions are synchronous and are called on worker
//! threads owned by the application crate; long operations accept a
//! progress callback and a shared cancellation flag.
