//! Bound reads for participant link requests.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, LockType, Query, SelectStatement};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) struct Read(SelectStatement);

impl Read {
    pub(super) async fn all(self, db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_all(db).await
    }

    pub(super) async fn scalar_optional(
        self,
        db: &mut PgConnection,
    ) -> Result<Option<String>, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_scalar_with(sql, args).fetch_optional(db).await
    }
}

pub(super) fn recent(cutoff: String) -> Read {
    let mut query = Query::select();
    query
        .column("request_id")
        .from(("private", "participant_invite_prior"))
        .and_where(
            Expr::col("created_at").gt(Expr::val(cutoff).cast_as("text").cast_as("timestamptz")),
        )
        .limit(10);
    Read(query)
}

pub(super) fn pending_expiry() -> Read {
    let mut query = Query::select();
    query
        .expr(Expr::col("expires_at").cast_as("text"))
        .from(("private", "participant_change_link"))
        .and_where(Expr::col("status").eq(Expr::Constant("pending".into())))
        .lock(LockType::Update);
    Read(query)
}
