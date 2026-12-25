use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn approval(
    db: &mut PgConnection,
    key: &str,
    person: &str,
    token: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("job_id")
            .from(("private", "block_assign_approvals"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .and_where(Expr::col("lecturer_id").eq(uuid(person)))
            .and_where(Expr::col("request_id").eq(uuid(token))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn reserved(
    db: &mut PgConnection,
    key: &str,
    person: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("job_id")
            .from(("private", "block_answers"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .and_where(Expr::col("lecturer_id").eq(uuid(person)))
            .and_where(Expr::col("response").eq(Expr::Constant("reserved".into()))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn remove_approval(
    db: &mut PgConnection,
    key: &str,
    person: &str,
    token: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "block_assign_approvals"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .and_where(Expr::col("lecturer_id").eq(uuid(person)))
            .and_where(Expr::col("request_id").eq(uuid(token)))
            .and_where(Expr::col("approved_by").eq(crate::invoice_repository::builder::auth_uid())),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn respond(
    db: &mut PgConnection,
    job: &str,
    desired: &str,
    at: String,
) -> Result<bool, sqlx::Error> {
    use sea_query::OnConflict;
    let table = "block_respond_answers";
    // The incoming choice is required. A NULL prior choice also needs updating.
    let old = Expr::col((table, "response"));
    let changed = old
        .clone()
        .is_null()
        .or(old.not_equals(("excluded", "response")));
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", table))
            .columns(["job_id", "lecturer_id", "response"])
            .values_panic([
                uuid(job),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(desired),
            ])
            .on_conflict(
                OnConflict::columns(["job_id", "lecturer_id"])
                    .update_column("response")
                    .value(
                        "changed_at",
                        Expr::val(at).cast_as("text").cast_as("timestamptz"),
                    )
                    .action_and_where(changed)
                    .to_owned(),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
}

fn offer_facts(key: &str) -> sea_query::SelectStatement {
    use crate::invoice_repository::builder::text;
    Query::select()
        .columns([
            "status",
            "authorized_publication",
            "provisional",
            "qualification",
            "own",
            "unblocked",
            "restricted",
            "confirmed",
            "company_internal",
            "own_lecturers_only",
            "company_teacher",
            "invited",
        ])
        .expr_as(text("plan_state"), "plan_state")
        .expr_as(text("audience"), "audience")
        .expr_as(text("claim_deadline"), "claim_deadline")
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("selection_ends_at"), "selection_ends_at")
        .from(("private", "block_offer_facts"))
        .and_where(Expr::col("job_id").eq(uuid(key)))
        .take()
}

fn windows(key: &str, now: Option<String>) -> sea_query::SelectStatement {
    use crate::invoice_repository::builder::text;
    let mut q = Query::select();
    q.columns(["status", "authorized_publication"])
        .expr_as(text("claim_deadline"), "claim_deadline")
        .and_where(Expr::col("job_id").eq(uuid(key)));
    if let Some(now) = now {
        q.column("assigned")
            .expr_as(text("boundary"), "boundary")
            .from(("private", "block_prior_windows"))
            .and_where(
                Expr::col("boundary").gt(Expr::val(now).cast_as("text").cast_as("timestamptz")),
            );
    } else {
        q.expr_as(text("starts_at"), "starts_at")
            .columns(["allowed", "provisional", "qualification"])
            .from(("private", "block_offer_slots"));
    }
    q
}
pub(super) fn eligibility<'a>(
    db: &'a mut PgConnection,
    key: &str,
    now: Option<String>,
) -> futures_core::stream::BoxStream<'a, Result<PgRow, sqlx::Error>> {
    let query = if now.is_some() {
        windows(key, now)
    } else {
        offer_facts(key)
    };
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch(db)
}
pub(in crate::invoice_repository) fn signatures(view: &str) -> &'static [&'static str] {
    use std::sync::LazyLock;
    static FACT: LazyLock<String> = LazyLock::new(|| statement(&offer_facts("")).0.0);
    static FACTS: LazyLock<[&str; 1]> = LazyLock::new(|| [&FACT]);
    static OFFER: LazyLock<String> = LazyLock::new(|| statement(&windows("", None)).0.0);
    static PRIOR: LazyLock<String> =
        LazyLock::new(|| statement(&windows("", Some(String::new()))).0.0);
    static OFFERS: LazyLock<[&str; 1]> = LazyLock::new(|| [&OFFER]);
    static PRIORS: LazyLock<[&str; 1]> = LazyLock::new(|| [&PRIOR]);
    match view {
        "block_offer_facts" => &*FACTS,
        "block_offer_slots" => &*OFFERS,
        "block_prior_windows" => &*PRIORS,
        _ => &[],
    }
}
