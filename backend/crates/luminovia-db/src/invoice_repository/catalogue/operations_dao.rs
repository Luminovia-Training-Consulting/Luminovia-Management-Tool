//! Catalogue access on the caller's actor-scoped transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Keyword, LockType, Order, Query, SelectStatement, UnionType};
use sqlx::{Error, PgConnection, postgres::PgRow};
fn time(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
async fn exists(db: &mut PgConnection, q: &mut SelectStatement) -> Result<bool, Error> {
    let (sql, args) = statement(q.limit(1));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn courses_manage(db: &mut PgConnection) -> Result<bool, Error> {
    exists(
        db,
        Query::select()
            .column("permission")
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").cast_as("text").eq("courses.manage")),
    )
    .await
}
pub(super) async fn privileged(db: &mut PgConnection) -> Result<bool, Error> {
    exists(
        db,
        Query::select()
            .column("role")
            .from(("private", "catalogue_roles"))
            .and_where(text("role").is_in(["admin", "owner"])),
    )
    .await
}
pub(super) async fn placement_full(db: &mut PgConnection) -> Result<bool, Error> {
    exists(
        db,
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "placement_write_classes"))
            .offset(99),
    )
    .await
}
pub(super) async fn requests_full(
    db: &mut PgConnection,
    since: String,
    limit: u64,
) -> Result<bool, Error> {
    if limit == 0 {
        return Ok(true);
    }
    exists(
        db,
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "request_write_recent"))
            .and_where(Expr::col("created_at").gt(time(since)))
            .offset(limit - 1),
    )
    .await
}
pub(super) async fn archive_runs(db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("published")
            .expr_as(text("archived_at"), "archived_at")
            .expr_as(text("organisation_id"), "organisation_id")
            .from_as(("private", "archive_write_runs"), "r")
            .order_by(("r", "id"), Order::Asc)
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn scheduled(db: &mut PgConnection) -> Result<Vec<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .distinct()
            .expr(text("course_run_id"))
            .from(("private", "archive_write_slots")),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
pub(super) async fn identity(db: &mut PgConnection) -> Result<Option<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("reader_identity", "id")).cast_as("text"))
            .column(("reader_installation", "edition"))
            .from(("private", "reader_identity"))
            .cross_join(("private", "reader_installation")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn course(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>, Error> {
    let times = Query::select()
        .expr(Expr::val(1))
        .from(("private", "catalogue_times"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("published")
            .expr_as(text("archived_at"), "archived_at")
            .expr_as(Expr::exists(times), "scheduled")
            .from(("private", "catalogue_course_runs"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn publication(db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
    let gross = Query::select()
        .column("gross")
        .from(("private", "pricing_capabilities"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(text("organisation_id"))
            .expr(text("creation_options"))
            .expr(text("publication_options"))
            .expr(text("published_platform_percent"))
            .expr(Expr::SubQuery(None, Box::new(gross.into())))
            .from(("private", "request_write_publication")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn last_request_slot(
    db: &mut PgConnection,
) -> super::Result<Option<jiff::Timestamp>> {
    let (sql, args) = statement(&slots());
    crate::invoice_repository::period::final_end(db, sqlx::query_with(sql, args)).await
}
fn slots() -> SelectStatement {
    Query::select()
        .expr(text("ends_at"))
        .from(("private", "request_write_slots"))
        .take()
}
fn feedback(class: &str, after: Option<&str>) -> SelectStatement {
    let mut entries = Query::select();
    entries
        .columns(["id", "comment"])
        .expr_as(Expr::col("score").cast_as("int"), "score")
        .from(("private", "class_ratings"))
        .and_where(Expr::col("class_id").eq(uuid(class)))
        .and_where(Expr::col("available_via_dispatch").or(Expr::col("premium")));
    entries.union(
        UnionType::All,
        Query::select()
            .columns(["id", "comment"])
            .expr(Expr::Keyword(Keyword::Null).cast_as("int"))
            .from(("private", "class_comments"))
            .and_where(Expr::col("class_id").eq(uuid(class)))
            .take(),
    );
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(["comment", "score"])
        .from_subquery(entries, "entries");
    if let Some(cursor) = after {
        q.and_where(Expr::col(("entries", "id")).gt(uuid(cursor)));
    }
    q.order_by(("entries", "id"), Order::Asc).limit(26).take()
}
pub(super) async fn ratings(
    db: &mut PgConnection,
    class: &str,
    after: Option<&str>,
) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = statement(&feedback(class, after));
    sqlx::query_with(sql, args).fetch_all(db).await
}
fn token_ranges(now: String) -> SelectStatement {
    let range = |active: bool| {
        let mut q = Query::select();
        q.expr_as(text("id"), "id").columns(["label", "scopes"]);
        for name in ["created_at", "expires_at", "last_used_at", "revoked_at"] {
            q.expr_as(text(name), name);
        }
        q.from_as(("private", "api_token_metadata"), "t");
        if active {
            q.and_where(Expr::col("revoked_at").is_null())
                .and_where(Expr::col("expires_at").gt(time(now.clone())));
        } else {
            q.and_where(
                Expr::col("revoked_at")
                    .is_not_null()
                    .or(Expr::col("expires_at").lte(time(now.clone()))),
            );
        }
        q.order_by(("t", "created_at"), Order::Desc)
            .order_by(("t", "id"), Order::Asc)
            .limit(100);
        Query::select()
            .column(sea_query::Asterisk)
            .from_subquery(q, "tokens")
            .take()
    };
    range(true).union(UnionType::All, range(false)).take()
}
pub(super) async fn tokens(db: &mut PgConnection, now: String) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = statement(&token_ranges(now));
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn lock_tokens(
    db: &mut PgConnection,
) -> Result<Vec<(String, Vec<String>)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("scopes")
            .from(("private", "api_access_write_revoke"))
            .and_where(Expr::col("revoked_at").is_null())
            .lock(LockType::Update),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn issue(
    db: &mut PgConnection,
    key: &str,
    label: &str,
    scopes: &[String],
    hash: Vec<u8>,
    expires: String,
) -> Result<String, Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "api_access_write_token"))
            .columns(["user_id", "label", "scopes", "secret_hash", "expires_at"])
            .values_panic([
                uuid(key),
                Expr::val(label.to_owned()),
                Expr::val(scopes.to_vec()),
                Expr::val(hash),
                time(expires),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
#[test]
fn separate_active_and_expired_caps() {
    let (sql, _) = statement(&token_ranges("timestamp-value".into()));
    assert_eq!(sql.0.matches("LIMIT").count(), 2);
    assert!(sql.0.contains("UNION ALL"));
    assert!(!sql.0.contains("timestamp-value"));
}
#[test]
fn feedback_pages_after_combining_sources() {
    let (sql, _) = statement(&feedback("class", Some("cursor")));
    assert_eq!(sql.0.matches("LIMIT").count(), 1);
    assert!(sql.0.contains(r#""entries"."id" >"#));
    assert!(!sql.0.contains("cursor"));
}
