//! Shared Rust QA test harness for database, HTTP/Auth API, Academy licensing,
//! takeover seeding, and OpenAPI/Zod schema contract verification.
//!
//! Integration test files in `backend/tests/` declare:
//! ```ignore
//! #![cfg(feature = "finance-db")]
//! pub mod qa;
//! ```
//!
//! The module is declared `pub` so each test crate exports the harness as its
//! public API: every binary uses a different subset, and `pub` keeps unused
//! public helpers from tripping `dead_code` without lint suppressions. Private
//! items must still be used.

pub mod academy;
pub mod api;
pub mod contracts;
pub mod db;
pub mod takeover;
pub mod util;

pub use util::QaError;

/// Returns `true` when `PORTAL_TEST_MODE=1` is set in the environment.
pub fn is_portal_test_mode() -> bool {
    std::env::var("PORTAL_TEST_MODE").ok().as_deref() == Some("1")
}

/// Checks `PORTAL_TEST_MODE=1`; if absent, prints a clear skip notice and returns
/// `false` so integration tests skip cleanly without `#[ignore]`.
pub fn require_portal_test_mode(suite: &str) -> bool {
    if is_portal_test_mode() {
        return true;
    }
    eprintln!(
        "SKIP {suite}: set PORTAL_TEST_MODE=1 to run isolated PostgreSQL/API integration tests."
    );
    false
}
