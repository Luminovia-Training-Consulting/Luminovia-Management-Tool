//! Administrative activity and redacted transport diagnostics.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments,
    period::{stamp, utc},
    records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
pub mod actions;
pub use audit::auth_clear_signature;
pub(crate) mod audit;
mod mail;
mod system;
mod transport_dao;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 OVERSIGHT_ROUTES,OversightRequest,oversight;
 Audit(audit::Page),"admin_audit_events",false,audit::page;
 Export(audit::Export),"export_admin_audit_events",false,audit::export;
 Clear(audit::Clear),"clear_administration_activity",true,audit::clear;
 Mail(Empty),"get_mail_configuration",false,mail::configuration;
 Failures(Empty),"mail_delivery_failures",false,mail::failures;
 System(Empty),"platform_system_overview",false,system::overview;
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "OversightEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
fn text(r: &PgRow, key: &str) -> Result<String> {
    Ok(r.try_get(key)?)
}
fn optional(r: &PgRow, key: &str) -> Result<Option<String>> {
    Ok(r.try_get(key)?)
}
fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get(key)?)
}
fn at(r: &PgRow, key: &str) -> Result<String> {
    instant(&text(r, key)?)
}
fn id(s: &str) -> Result<String> {
    super::parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
pub(super) async fn configuration(db: &mut PgConnection) -> Result<Value> {
    mail::configuration(db, Empty {}).await
}

impl InvoiceRepository {
    /// Status needs the same authorization as configuration, but should
    /// never read hosts, addresses or the protocol check history.
    pub async fn authorize_mail_status(&self, session: InvoiceSession) -> Result<()> {
        let mut tx = self
            .request_transaction(&session, false, "/rpc/get_mail_configuration", false, false)
            .await?;
        transport_dao::available(&mut tx).await?.ok_or(DENIED)?;
        tx.commit().await?;
        Ok(())
    }
}
