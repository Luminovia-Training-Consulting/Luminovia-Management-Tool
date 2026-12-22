//! Ported Academy CLI B integration tests covering:
//! - `scripts/runtime-academy-client-assets.test.mjs`
//! - `scripts/runtime-academy-licence.test.mjs`
//! - `scripts/runtime-academy-runtime-config.test.mjs`
//! - `scripts/academy-mail-profile.mjs`, `scripts/academy-runtime-handoff.mjs`, `scripts/extract-git-archive.mjs`

#![cfg(feature = "finance-db")]

pub mod qa;

#[path = "ops_academy_cli_b/client_assets.rs"]
mod client_assets;
#[path = "ops_academy_cli_b/helpers.rs"]
mod helpers;
#[path = "ops_academy_cli_b/licence.rs"]
mod licence;
#[path = "ops_academy_cli_b/runtime_config.rs"]
mod runtime_config;
