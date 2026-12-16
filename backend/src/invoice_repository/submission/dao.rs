use super::{DENIED, PgConnection, PgRow, Result};
use crate::invoice_repository::{
    builder::{statement, text, uuid},
    context_dao::Lock,
};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, LockType, Query, SelectStatement, WithQuery,
};

pub(super) async fn receipt(
    db: &mut PgConnection,
    expense: &str,
    version: &str,
) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("version_id"), "version_id")
            .columns(["original_name", "mime_type", "sha256"])
            .expr_as(Expr::col("size_bytes").cast_as("bigint"), "size_bytes")
            .from(("private", "submission_receipt"))
            .and_where(Expr::col("id").eq(uuid(expense)))
            .and_where(Expr::col("version_id").eq(uuid(version))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

fn materialize(name: &'static str, q: &mut SelectStatement) -> CommonTableExpression {
    let mut cte = CommonTableExpression::new();
    cte.table_name(name).materialized(true).query(q.take());
    cte
}

// Materialized dependencies enforce profile, actor lock, invoice lock in
// that order. Keep the same hash namespace as the payment reviewer.
pub(super) async fn lock_actor(db: &mut PgConnection) -> Result<()> {
    let actor = materialize(
        "actor",
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "submission_lock_profile"))
            .lock_shared(),
    );
    let owner = materialize(
        "actor_lock",
        Query::select()
            .expr_as(Lock::column("", "id"), "held")
            .from("actor"),
    );
    let invoice = materialize(
        "invoice_lock",
        Query::select()
            .expr_as(Lock::column("invoice:", "id"), "held")
            .from("actor")
            .cross_join("actor_lock"),
    );
    let q = Query::select()
        .column(("actor", "id"))
        .from("actor")
        .cross_join("invoice_lock")
        .take();
    let (sql, args) = statement(WithQuery::new().cte(actor).cte(owner).cte(invoice).query(q));
    sqlx::query_scalar_with::<_, String, _>(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn lock_pdf(db: &mut PgConnection) -> Result<()> {
    let versions = ("private", "submission_lock_version");
    let join = Expr::col(("v", "document_id")).equals(("d", "id"));
    let doc = materialize(
        "locked_pdf",
        Query::select()
            .column(("d", "id"))
            .from_as(("private", "submission_lock_pdf"), "d")
            .join_as(JoinType::InnerJoin, versions, "v", join.clone())
            .lock_with_tables(LockType::Share, ["d"]),
    );
    let q = Query::select()
        .column(("v", "id"))
        .from_as("locked_pdf", "d")
        .join_as(JoinType::InnerJoin, versions, "v", join)
        .lock_with_tables(LockType::Share, ["v"])
        .take();
    let (sql, args) = statement(WithQuery::new().cte(doc).query(q));
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn evidence(db: &mut PgConnection) -> Result<(bool, bool, Option<String>)> {
    let (sql, args) = statement(
        Query::select()
            .columns(["customer_invoice", "customer_credit", "intake_status"])
            .from(("private", "submission_evidence")),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
