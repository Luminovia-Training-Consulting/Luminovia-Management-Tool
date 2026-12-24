//! Registration-scoped reads and resource writes. Never materialize an entire score table.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Func, JoinType, OnConflict, Order, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) async fn columns(
    db: &mut PgConnection,
    after: Option<String>,
    limit: u64,
) -> Result<Vec<PgRow>, Error> {
    let mut q = Query::select();
    q.expr_as(text("id"), "item")
        .column("label")
        .expr(text("maximum"))
        .from(("private", "placement_columns"))
        .order_by("id", Order::Asc)
        .limit(limit);
    if let Some(after) = after {
        q.and_where(Expr::col("id").gt(uuid(&after)));
    }
    let (s, a) = statement(&q);
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn graded(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<Vec<(String, i64)>, Error> {
    let (s, a) = statement(
        Query::select()
            .expr(text("line_item_id"))
            .expr(Func::count(Expr::col("score_ratio")).cast_as("bigint"))
            .from(("private", "placement_scores"))
            .and_where(uuid_set("line_item_id", ids))
            .and_where(Expr::col("score_ratio").is_not_null())
            .group_by_col("line_item_id"),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) fn scores<'a>(
    db: &'a mut PgConnection,
    ids: Vec<&str>,
) -> BoxStream<'a, Result<PgRow, Error>> {
    let mut columns = Query::select();
    columns.expr_as(
        Func::cust("unnest").arg(
            Expr::val(ids.into_iter().map(str::to_owned).collect::<Vec<_>>())
                .cast_as("text[]")
                .cast_as("uuid[]"),
        ),
        "item",
    );
    let mut first = Query::select();
    first
        .columns([
            "subject_id",
            "name",
            "score_ratio",
            "score_maximum",
            "grading_progress",
            "comment",
        ])
        .from(("private", "placement_scores"))
        .and_where(Expr::col("line_item_id").equals(("c", "item")))
        .order_by("name", Order::Asc)
        .order_by("subject_id", Order::Asc)
        .limit(100);
    let (s, a) = statement(
        Query::select()
            .expr(text("item"))
            .expr(text("subject_id"))
            .column("name")
            .expr(text("score_ratio"))
            .expr(text("score_maximum"))
            .columns(["grading_progress", "comment"])
            .from_subquery(columns, "c")
            .join_lateral(JoinType::InnerJoin, first, "s", Expr::Constant(true.into()))
            .order_by(("c", "item"), Order::Asc)
            .order_by(("s", "name"), Order::Asc)
            .order_by(("s", "subject_id"), Order::Asc),
    );
    sqlx::query_with(s, a).fetch(db)
}
pub(super) async fn publish(
    db: &mut PgConnection,
    id: &str,
    registration: &str,
    name: &str,
    url: &str,
    custom: String,
) -> Result<bool, Error> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "placement_publish"))
            .columns(["id", "registration_id", "title", "target_uri", "custom"])
            .values_panic([
                uuid(id),
                uuid(registration),
                Expr::val(name.to_owned()),
                Expr::val(url.to_owned()),
                Expr::val(custom).cast_as("text").cast_as("jsonb"),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) async fn active(db: &mut PgConnection) -> Result<bool, Error> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "placement_resource"))
            .and_where(Expr::col("active"))
            .limit(1),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}

pub(super) async fn full(db: &mut PgConnection) -> Result<bool, Error> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "placement_registration_facts"))
            .limit(1)
            .offset(19),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn xapi_available(db: &mut PgConnection) -> Result<bool, Error> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "xapi_backend_identity"))
            .limit(2),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?.len() == 1)
}
pub(super) async fn xapi_key(pool: &sqlx::PgPool) -> Result<Vec<u8>, Error> {
    let (s, a) = statement(
        Query::select()
            .column("pseudonym_key")
            .from(("private", "xapi_backend_identity")),
    );
    sqlx::query_scalar_with(s, a).fetch_one(pool).await
}
pub(super) async fn withdraw(db: &mut PgConnection) -> Result<bool, Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "placement_withdraw"))
            .value("active", false)
            .and_where(Expr::col("active")),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
