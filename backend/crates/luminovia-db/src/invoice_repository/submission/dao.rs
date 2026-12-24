use super::{DENIED, PgConnection, PgRow, Result};
use crate::invoice_repository::builder::SelectFromChecked as _;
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
pub(super) async fn reserved(db: &mut PgConnection, ids: &[String]) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "series_approvals"))
            .and_where(Expr::col("mine"))
            .and_where(crate::invoice_repository::builder::uuid_set(
                "claim_id", ids,
            ))
            .and_where(Expr::col("revoked_at").is_null())
            .limit(1),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn approval(
    db: &mut PgConnection,
    id: &str,
    series: bool,
) -> Result<(String, PgRow)> {
    let (lock, view) = if series {
        ("submission_lock_series", "series_approvals")
    } else {
        ("submission_lock_exception", "series_exceptions")
    };
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col(("c", "id")).cast_as("text"))
            .from_as(("private", "submission_lock_claim"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", lock),
                "a",
                Expr::col(("a", "claim_id")).equals(("c", "id")),
            )
            .lock_with_tables(LockType::Update, ["c", "a"]),
    );
    let claim: String = sqlx::query_scalar_with(s, a)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let mut q = Query::select();
    for field in ["id", "currency", "due_on", "basis"] {
        q.expr_as(text(field), field);
    }
    q.expr_as(Expr::col("revoked_at").is_not_null(), "revoked");
    if series {
        q.expr_as(text("gross_amount"), "gross_amount")
            .expr_as(text("credit_amount"), "credit_amount")
            .column("kind")
            .expr_as(
                Expr::col("credited_payment_ids").cast_as("text[]"),
                "credits",
            );
    } else {
        q.expr_as(text("amount"), "amount");
    }
    let (s, a) = statement(
        q.from(("private", view))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("claim_id").eq(uuid(&claim)))
            .and_where(Expr::col("mine")),
    );
    let row = sqlx::query_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok((claim, row))
}
pub(super) async fn credits(
    db: &mut PgConnection,
    invoice: &str,
    credits: &[String],
) -> sqlx::Result<u64> {
    let payments = Query::select()
        .expr(uuid(invoice))
        .expr(
            sea_query::Func::cust("unnest").arg(
                Expr::val(credits.to_vec())
                    .cast_as("text[]")
                    .cast_as("uuid[]"),
            ),
        )
        .take();
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "submission_write_credits"))
            .columns(["invoice_id", "payment_id"])
            .select_from_checked(payments),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
