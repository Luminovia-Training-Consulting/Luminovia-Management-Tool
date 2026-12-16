use super::Channel;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{Error, PgConnection};
impl Channel {
    pub(super) async fn lock_policy(&self, db: &mut PgConnection) -> Result<Option<String>, Error> {
        let view = match self {
            Self::Account => "account_role_policy",
            Self::Identity => "identity_role_policy",
        };
        let (sql, args) = statement(
            Query::select()
                .column("mode")
                .from(("private", view))
                .lock_shared(),
        );
        sqlx::query_scalar_with(sql, args).fetch_optional(db).await
    }
    pub(super) async fn verified_factor(
        &self,
        db: &mut PgConnection,
        user: &str,
    ) -> Result<bool, Error> {
        let view = match self {
            Self::Account => "account_role_factor",
            Self::Identity => "identity_role_factor",
        };
        let (sql, args) = statement(
            Query::select()
                .expr(Expr::Constant(1.into()))
                .from(("private", view))
                .and_where(Expr::col("user_id").eq(uuid(user)))
                .limit(1),
        );
        Ok(sqlx::query_with(sql, args)
            .fetch_optional(db)
            .await?
            .is_some())
    }
}
