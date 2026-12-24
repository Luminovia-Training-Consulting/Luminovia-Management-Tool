//! Only preview, confirmation and contact reassignment use this identity.
//! It can inspect dependencies across tenants but cannot remove source rows.
use super::*;
use sqlx::{
    Postgres, Transaction,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::time::Duration;

#[path = "connection_dao.rs"]
mod dao;
use dao::Mode;
impl InvoiceRepository {
    pub async fn with_deletion(mut self, options: PgConnectOptions) -> Result<Self> {
        self.deletion = Some(
            PgPoolOptions::new()
                .max_connections(1)
                .min_connections(0)
                .acquire_timeout(Duration::from_secs(2))
                .idle_timeout(Some(Duration::from_secs(60)))
                .max_lifetime(Some(Duration::from_secs(900)))
                .test_before_acquire(false)
                .after_connect(|db, _| Box::pin(dao::validate(db)))
                .connect_with(options)
                .await?,
        );
        Ok(self)
    }
    pub(in crate::invoice_repository) async fn deletion_transaction(
        &self,
        session: &InvoiceSession,
        path: &'static str,
    ) -> Result<Transaction<'static, Postgres>> {
        let setup = match path {
            "/rpc/preview_course_deletions" | "/rpc/deletion_preview" => Mode::Preview,
            "/rpc/deletion_confirm"
            | "/rpc/platform_json_plan"
            | "/rpc/reassign_organisation_contact" => Mode::Confirm,
            _ => return Err(DENIED),
        };
        let pool = self.deletion.as_ref().ok_or(ReadError::Unavailable)?;
        // Keep actor/MFA/edition authorization on the authenticated reader pool:
        // the deletion login is enforced to have rolbypassrls, no role memberships,
        // row_security=off, and no SELECT grants on reader_identity/portal_sign_in.
        self.scoped(session, false, path).await?.commit().await?;
        let statement_timeout = if path == "/rpc/platform_json_plan" {
            "15s"
        } else {
            "5s"
        };
        let claims = json!({"sub":session.actor.to_string(),"role":"authenticated","aal":session.assurance,"session_id":session.session_id});
        dao::begin(pool, setup, statement_timeout, claims.to_string(), path)
            .await
            .map_err(Into::into)
    }
}
