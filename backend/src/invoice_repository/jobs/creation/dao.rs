//! All creator reads share the writer's projection scope and transaction.
use super::{Access, PgConnection, Result, Timestamp, bounded, utc};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Order, Query};
use sqlx::postgres::PgRow;

pub(super) async fn times(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from_as(("private", "creation_times"), "s")
            .and_where(Expr::col("course_run_id").eq(uuid(key)))
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit(crate::invoice_repository::MAX_PAYMENTS as u64 + 1),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn access(db: &mut PgConnection) -> Result<Access> {
    let course = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq("courses.manage"))
        .take();
    let staff = Query::select()
        .column("role")
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in([
            Expr::Constant("admin".into()),
            Expr::Constant("management".into()),
        ]))
        .take();
    let (sql, args) = statement(
        Query::select()
            .columns(["gross", "price_own"])
            .expr(Expr::exists(course))
            .expr(Expr::exists(staff))
            .from(("private", "pricing_capabilities")),
    );
    let (gross, own, course, staff) = sqlx::query_as_with(sql, args).fetch_one(db).await?;
    Ok(Access {
        gross,
        own,
        course,
        staff,
    })
}

pub(super) async fn net_setting(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select().expr(
            Func::cust("pg_catalog.current_setting")
                .arg("luminovia.plan_net")
                .arg(true),
        ),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn preset(
    db: &mut PgConnection,
    id: &str,
    revision: i64,
    company: &str,
    currency: &str,
) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("configuration"))
            .from(("private", "create_job_presets"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("revision").eq(revision))
            .and_where(Expr::col("organisation_id").eq(uuid(company)))
            .and_where(Expr::col("currency").eq(currency.to_owned()))
            .lock(LockType::Share),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

fn draft_query(key: &str, run: Option<&str>) -> sea_query::SelectStatement {
    let course = Expr::col("course_run_id");
    Query::select()
        .column("revision")
        .expr_as(text("updated_at"), "updated_at")
        .column("state")
        .expr_as(text("payload"), "payload")
        .expr_as(text("job_id"), "job_id")
        .column("confirmation_hash")
        .from(("private", "creator_drafts"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(match run {
            Some(id) => course.eq(uuid(id)),
            None => course.is_null(),
        })
        .lock(LockType::Update)
        .take()
}
pub(super) async fn draft(
    db: &mut PgConnection,
    key: &str,
    run: Option<&str>,
) -> Result<Option<PgRow>> {
    let (sql, args) = statement(&draft_query(key, run));
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn drafts_at_limit(db: &mut PgConnection, limit: u64) -> Result<bool> {
    let Some(offset) = limit.checked_sub(1) else {
        return Ok(true);
    };
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val(true))
            .from(("private", "creator_drafts"))
            .and_where(Expr::col("state").eq("editing"))
            .limit(1)
            .offset(offset),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) struct DraftUpdate<'a> {
    pub key: &'a str,
    pub version: i32,
    pub next: i32,
    pub state: &'static str,
    pub payload: String,
    pub digest: Option<String>,
    pub job: Option<String>,
}

pub(super) async fn update_draft(db: &mut PgConnection, change: DraftUpdate<'_>) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "creator_drafts"))
            .value("revision", change.next)
            .value(
                "updated_at",
                Expr::val(utc(Timestamp::now()))
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .value(
                "payload",
                Expr::val(change.payload).cast_as("text").cast_as("jsonb"),
            )
            .value("state", change.state)
            .value("confirmation_hash", change.digest)
            .value(
                "job_id",
                Expr::val(change.job).cast_as("text").cast_as("uuid"),
            )
            .and_where(Expr::col("id").eq(uuid(change.key)))
            .and_where(Expr::col("revision").eq(change.version))
            .and_where(Expr::col("state").eq("editing")),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standalone_draft_cannot_lock_a_linked_run() {
        let (sql, args) = statement(&draft_query("draft", None));
        assert!(sql.0.contains(r#""course_run_id" IS NULL"#));
        assert!(sql.0.ends_with("FOR UPDATE"));
        assert_eq!(args.0.0.len(), 1);
        let (linked, values) = statement(&draft_query("draft", Some("run")));
        assert!(!linked.0.contains("IS NULL"));
        assert!(linked.0.ends_with("FOR UPDATE"));
        assert_eq!(values.0.0.len(), 2);
    }
}
