//! Academy CLI A operational subcommands for `luminovia-ops`.

pub mod brand_assets;
pub mod browser_build;
pub mod browser_inventory;
pub mod browser_package;
pub mod check_public;
pub mod common;
pub mod contract;
pub mod contract_groups;
pub mod crypto_tools;
pub mod customer_draft;
pub mod customer_fulfilment;
pub mod draft_parse;
pub mod draft_registry;
pub mod draft_schema;
pub mod host_preflight;
pub mod install_browser;
pub mod installation;
pub mod maintenance_lock;

use std::fmt;
use std::process::ExitCode;

/// Typed error returned by Academy CLI A operations.
#[derive(Debug, Clone)]
pub struct AcademyError {
    pub code: &'static str,
    pub message: String,
    pub exit_code: u8,
}

impl AcademyError {
    /// Construct an error with a fixed machine code, display message, and exit status.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            exit_code: 1,
        }
    }

    /// Construct an error with a custom process exit code (for example exit code 2).
    pub fn with_exit(code: &'static str, message: impl Into<String>, exit_code: u8) -> Self {
        Self {
            code,
            message: message.into(),
            exit_code,
        }
    }
}

impl fmt::Display for AcademyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AcademyError {}

impl From<String> for AcademyError {
    fn from(value: String) -> Self {
        Self::new("academy_error", value)
    }
}

/// Entrypoint for `--academy-browser-inventory`.
pub async fn run_academy_browser_inventory(args: &[String]) -> ExitCode {
    browser_inventory::run_inventory(args).await
}

/// Entrypoint for `--academy-browser-package`.
pub async fn run_academy_browser_package(args: &[String]) -> ExitCode {
    browser_build::run_package(args).await
}

/// Entrypoint for `--academy-check-public`.
pub async fn run_academy_check_public(args: &[String]) -> ExitCode {
    check_public::run(args).await
}

/// Entrypoint for `--academy-customer-draft`.
pub async fn run_academy_customer_draft(args: &[String]) -> ExitCode {
    customer_draft::run(args).await
}

/// Entrypoint for `--academy-host-preflight`.
pub async fn run_academy_host_preflight(args: &[String]) -> ExitCode {
    host_preflight::run(args).await
}

/// Entrypoint for `--academy-install-browser`.
pub async fn run_academy_install_browser(args: &[String]) -> ExitCode {
    install_browser::run(args).await
}
