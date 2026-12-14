//! Only preview, confirmation and contact reassignment use this identity.
//! It can inspect dependencies across tenants but cannot remove source rows.
use super::*;
use sqlx::{
    Postgres, Transaction,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::time::Duration;

const REVIEW_ROLE: &str = "select r.rolcanlogin and r.rolbypassrls and current_user=session_user
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_catalog.pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and not exists(select from pg_catalog.pg_class c where c.relkind in ('r','p')
 and c.relnamespace in ('auth'::regnamespace,'public'::regnamespace,'private'::regnamespace)
 and has_table_privilege(r.oid,c.oid,'DELETE,TRUNCATE'))
 and has_table_privilege(r.oid,'private.deletion_plans','SELECT')
 and has_table_privilege(r.oid,'private.handover_owned_plan','DELETE')
 from pg_catalog.pg_roles r where r.rolname=session_user";
impl InvoiceRepository {
    pub async fn with_deletion(mut self, options: PgConnectOptions) -> Result<Self> {
        self.deletion = Some(
            PgPoolOptions::new()
                .max_connections(2)
                .acquire_timeout(Duration::from_secs(2))
                .after_connect(|db, _| {
                    Box::pin(async move {
                        let ok: bool = sqlx::query_scalar(REVIEW_ROLE).fetch_one(db).await?;
                        if !ok {
                            return Err(sqlx::Error::Protocol("invalid review login".into()));
                        }
                        Ok(())
                    })
                })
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
        let isolation = match path {
            "/rpc/preview_course_deletions" | "/rpc/deletion_preview" => {
                "set transaction isolation level repeatable read, read write"
            }
            "/rpc/deletion_confirm"
            | "/rpc/platform_json_plan"
            | "/rpc/reassign_organisation_contact" => {
                "set transaction isolation level read committed, read write"
            }
            _ => return Err(DENIED),
        };
        let pool = self.deletion.as_ref().ok_or(ReadError::Unavailable)?;
        self.scoped(session, false, path).await?.commit().await?;
        let mut tx = pool.begin().await?;
        sqlx::query(isolation).execute(&mut *tx).await?;
        for setting in [
            "set local search_path=''",
            "set local statement_timeout='5s'",
            "set local lock_timeout='2s'",
            "set local row_security=off",
            "set local datestyle='ISO, YMD'",
        ] {
            sqlx::query(setting).execute(&mut *tx).await?;
        }
        let claims = json!({"sub":session.actor.to_string(),"role":"authenticated","aal":session.assurance,"session_id":session.session_id});
        sqlx::query(crate::invoice_repository::REQUEST)
            .bind(claims.to_string())
            .bind(path)
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }
}
