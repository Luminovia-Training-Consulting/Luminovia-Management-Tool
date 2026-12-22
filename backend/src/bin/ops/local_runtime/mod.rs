//! Native Rust local runtime, supervisor, QA memory/snapshot, and CLI modules.
//!
//! Replaces:
//! - `scripts/runtime-cli.mjs`
//! - `scripts/runtime-supervisor.mjs`
//! - `scripts/runtime-lib.mjs`
//! - `scripts/runtime-network.mjs`
//! - `scripts/runtime-snapshot.mjs`
//! - `scripts/runtime-local-check.mjs`
//! - `scripts/runtime-persistence-check.mjs`
//! - `scripts/runtime-qa-memory.mjs`
//!
//! Reuses `local_ops.rs` for `local-bootstrap`, `local-credentials`,
//! `local-env`, `local-functions-ready`, `local-reset`, and `local-seed`.

pub mod check;
pub mod cli;
pub mod command;
pub mod helpers;
pub mod migration;
pub mod network;
pub mod persistence;
mod persistence_probe;
pub mod qa_memory;
pub mod redact;
#[cfg(test)]
pub mod snapshot;
pub mod supervisor;
pub mod supervisor_dao;
mod supervisor_startup;

use std::fmt;

/// Protocol version stored in `.local/runtime.json` (`runtimeVersion`).
pub const RUNTIME_VERSION: u64 = 4;

/// Machine-distinguishable categories for local runtime and supervisor errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeErrorKind {
    PortalBindFailed,
    PortalProjectRunning,
    Config,
    Docker,
    Io,
    Network,
    Process,
    Timeout,
    Cancelled,
    Http,
    Verification,
    InvalidInput,
}

/// Typed operational error surfaced by local runtime management and supervision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeError {
    pub kind: RuntimeErrorKind,
    pub message: String,
}

impl RuntimeError {
    /// Creates a new `RuntimeError` with the specified category and message.
    pub fn new(kind: RuntimeErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// Creates a `PortalBindFailed` error (surfaced as actionable startup message).
    pub fn bind_failed(message: impl Into<String>) -> Self {
        Self::new(RuntimeErrorKind::PortalBindFailed, message)
    }

    /// Creates a `PortalProjectRunning` error (surfaced as actionable startup message).
    pub fn project_running(message: impl Into<String>) -> Self {
        Self::new(RuntimeErrorKind::PortalProjectRunning, message)
    }

    /// Creates a `Cancelled` error.
    pub fn cancelled(message: impl Into<String>) -> Self {
        Self::new(RuntimeErrorKind::Cancelled, message)
    }

    /// Returns `true` when this error message is safe and actionable for `.local/runtime.json`.
    pub const fn is_actionable_startup_error(&self) -> bool {
        matches!(
            self.kind,
            RuntimeErrorKind::PortalBindFailed | RuntimeErrorKind::PortalProjectRunning
        )
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RuntimeError {}

impl From<String> for RuntimeError {
    fn from(message: String) -> Self {
        Self::new(RuntimeErrorKind::Process, message)
    }
}
