//! Bound handoff response queries. The caller retains the transaction and
//! checks the returned permission flags before making any changes.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use sqlx::{PgConnection, postgres::PgRow};

/// Read the same party and history facts before and after acquiring locks.
pub(super) async fn parties(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let mut query = Query::select();
    for column in [
        "original_claim_id",
        "lecturer_id",
        "target_user_id",
        "job_id",
        "proposed_by",
    ] {
        query.expr_as(Expr::col(("p", column)).cast_as("text"), column);
    }
    query.expr(Expr::col(("p", "proposer_can_manage")));
    for column in ["original", "recipient", "proposer", "manager"] {
        query.expr(Expr::col(("h", column)));
    }
    query
        .from_as(("private", "handoff_parties"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "handoff_history"),
            "h",
            Expr::col(("p", "id")).equals(("h", "id")),
        )
        .and_where(Expr::col(("p", "id")).eq(uuid(key)));
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

/// A repeated acceptance returns only a claim belonging to the current actor.
pub(super) async fn accepted_state(
    db: &mut PgConnection,
    claim: &str,
    job: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("status")
            .from(("private", "handoff_write_claims"))
            .and_where(Expr::col("id").eq(uuid(claim)))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(Expr::col("lecturer_id").eq(crate::invoice_repository::builder::auth_uid())),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
