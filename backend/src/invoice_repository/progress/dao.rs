//! Shared policy projection for the editor and subject status.
//! Signed review lookups stream keys before accessing the selected revision.
use super::{DENIED, PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use sqlx::{Postgres, query::Query as Bound};
use std::sync::LazyLock;
pub(super) type Rows<'a, T = PgRow> = std::pin::Pin<
    Box<dyn futures_core::Stream<Item = std::result::Result<T, sqlx::Error>> + Send + 'a>,
>;
pub(super) type Ordered = Bound<'static, Postgres, sqlx::postgres::PgArguments>;

pub(super) async fn context(db: &mut PgConnection) -> Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("actor"), "actor")
            .columns([
                "manager",
                "teacher",
                "premium",
                "internal",
                "writable",
                "jobs",
                "staff",
                "title",
                "time_zone",
                "locale",
            ])
            .from(("private", "progress_context")),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
fn fields() -> SelectStatement {
    let mut q = Query::select();
    for field in [
        "version",
        "attendance_percent",
        "competency_pin",
        "lecturer_verification",
    ] {
        q.column(("p", field));
    }
    for field in [
        "assignment_id",
        "competency_id",
        "minimum_level_id",
        "target_at",
        "created_at",
    ] {
        q.expr_as(Expr::col(("p", field)).cast_as("text"), field);
    }
    q
}
pub(super) async fn policy(db: &mut PgConnection, version: i32) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        fields()
            .from_as(("private", "progress_policies"), "p")
            .and_where(Expr::col(("p", "version")).eq(version)),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn facts(db: &mut PgConnection) -> Result<PgRow> {
    let assignment = Query::select()
        .column("title")
        .from(("private", "progress_assignments"))
        .and_where(Expr::col("id").equals(("p", "assignment_id")))
        .take();
    let framework = Query::select()
        .expr(text("content"))
        .from(("private", "progress_framework"))
        .and_where(Expr::col("revision").equals(("p", "competency_pin")))
        .limit(1)
        .take();
    let (sql, args) = statement(
        fields()
            .expr_as(Expr::col(("s", "status")).cast_as("text"), "status")
            .expr_as(Expr::from(assignment), "assignment_title")
            .expr_as(Expr::from(framework), "framework_body")
            .from_as(("private", "progress_subject"), "s")
            .join_as(
                JoinType::LeftJoin,
                ("private", "progress_policies"),
                "p",
                Expr::col(("p", "version")).equals(("s", "policy_version")),
            ),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
fn keys() -> SelectStatement {
    Query::select()
        .column("attempt_no")
        .expr(text("id"))
        .column("version")
        .from(("private", "progress_review_facts"))
        .take()
}
fn state(id: &str, version: i32) -> SelectStatement {
    Query::select()
        .expr(text("state"))
        .from(("private", "progress_review_facts"))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("version").eq(version))
        .take()
}
pub(in crate::invoice_repository) fn signatures() -> &'static [&'static str] {
    static SQL: LazyLock<[String; 2]> =
        LazyLock::new(|| [keys(), state("", 0)].map(|q| statement(&q).0.0));
    static LIST: LazyLock<[&str; 2]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    &*LIST
}
pub(super) async fn review_state(db: &mut PgConnection) -> Result<Option<String>> {
    type Key = (i32, String, Option<i32>);
    let mut latest: Option<Key> = None;
    {
        let (sql, args) = statement(&keys());
        let mut rows = sqlx::query_as_with::<_, Key, _>(sql, args).fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            latest = std::cmp::max(latest, Some(row?));
        }
    }
    let Some((_, key, Some(version))) = latest else {
        return Ok(None);
    };
    let (sql, args) = statement(&state(&key, version));
    Ok(Some(
        sqlx::query_scalar_with(sql, args).fetch_one(db).await?,
    ))
}
#[test]
fn signed_revision_query_uses_the_installed_projection() {
    let (sql, _) = statement(&state("hidden", 42));
    assert_eq!(sql.0, signatures()[1]);
    assert!(!sql.0.as_str().contains("hidden"));
    assert!(!signatures()[0].contains("state"));
}
