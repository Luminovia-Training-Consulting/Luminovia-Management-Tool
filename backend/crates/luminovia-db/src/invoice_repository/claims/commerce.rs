//! One event ID for every eligible subscription. Writer and deliveries share
//! the receivable transaction, including its idempotency checks.
use super::{INVALID, PgConnection, Result, STALE};

mod dao;
pub(super) use luminovia_domain::commerce_source as source;

mod write_dao;
pub use write_dao::commerce_signature;
pub(super) use write_dao::{Command, Invoice};
