//! Batch-1 operational runtime tests ported from `scripts/runtime-*.test.mjs`.
//!
//! Purely frontend tests (`tests/frontend-checks/runtime-theme-contrast.test.mjs`,
//! `tests/frontend-checks/runtime-vite-watch.test.mjs`) remain in Node.
#![cfg(feature = "finance-db")]

#[path = "ops_runtime_1/academy_browser.rs"]
mod academy_browser;
#[path = "ops_runtime_1/academy_ops.rs"]
mod academy_ops;
#[path = "ops_runtime_1/academy_package.rs"]
mod academy_package;
#[path = "ops_runtime_1/academy_workflows.rs"]
mod academy_workflows;
#[path = "ops_runtime_1/ci_policy.rs"]
mod ci_policy;
#[path = "ops_runtime_1/docs_and_policy.rs"]
mod docs_and_policy;
#[path = "ops_runtime_1/helpers.rs"]
mod helpers;
#[path = "ops_runtime_1/integrations.rs"]
mod integrations;
#[path = "ops_runtime_1/local_ops.rs"]
mod local_ops;
#[path = "ops_runtime_1/migrations_and_h5p.rs"]
mod migrations_and_h5p;
#[path = "ops_runtime_1/runtime_helpers.rs"]
mod runtime_helpers;
#[path = "ops_runtime_1/webhooks_and_mail.rs"]
mod webhooks_and_mail;
