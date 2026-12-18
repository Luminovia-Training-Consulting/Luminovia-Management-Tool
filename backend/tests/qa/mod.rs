//! Shared Rust QA test harness for database, HTTP/Auth API, Academy licensing,
//! takeover seeding, and OpenAPI/Zod schema contract verification.
//!
//! Integration test files in `backend/tests/` declare:
//! ```ignore
//! #![cfg(feature = "finance-db")]
//! mod qa;
//! ```
#![allow(dead_code)]

pub mod academy;
pub mod api;
pub mod contracts;
pub mod db;
pub mod takeover;
pub mod util;

#[allow(unused_imports)]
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
