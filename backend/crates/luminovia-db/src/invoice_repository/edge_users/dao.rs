use super::{BAD, PgConnection, PgRow, ReadError, Result};
use crate::invoice_repository::{
    amendments,
    builder::{statement, text},
};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use std::sync::LazyLock;
pub(super) async fn actor(db: &mut PgConnection) -> Result<String> {
    let (s, a) = statement(
        Query::select()
            .expr(crate::invoice_repository::builder::auth_uid().cast_as("text"))
            .and_where(
                Expr::from(Func::cust("current_setting").arg("request.path").arg(true))
                    .eq("/rpc/reserve_invitation"),
            ),
    );
    sqlx::query_scalar_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)
}
pub(super) async fn entries(db: &mut PgConnection, locale: &str) -> Result<Vec<PgRow>> {
    let label = match locale {
        "de" => "label_de",
        "en" => "label_en",
        _ => return Err(BAD),
    };
    let (s, a) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["label_de", "label_en", "archived", "verified"])
            .expr_as(text("valid_until"), "valid_until")
            .expr_as(
                Expr::col("record_version").cast_as("bigint"),
                "record_version",
            )
            .columns(["bound", "withdrawn", "original_name"])
            .expr_as(Expr::col("version").cast_as("bigint"), "version")
            .column("sha256")
            .expr_as(text("bound_at"), "bound_at")
            .from(("private", "passport_topics"))
            .order_by_expr(Func::lower(Expr::col(label)).into(), Order::Asc)
            .order_by(("passport_topics", "id"), Order::Asc)
            .limit(251),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
fn versions_query() -> SelectStatement {
    Query::select()
        .expr(text("topic_id"))
        .column("version")
        .from(("private", "passport_versions"))
        .limit(50001)
        .take()
}
fn events_query(ids: &[String], numbers: Vec<Option<i32>>) -> SelectStatement {
    // Keep nullable revision slots aligned: an absent revision cannot match.
    let revisions = numbers
        .into_iter()
        .map(|n| n.map(|n| n.to_string()).unwrap_or_default())
        .collect::<Vec<_>>();
    let picked = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]")),
            "topic",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(revisions).cast_as("text[]")),
            "revision",
        )
        .take();
    let revision = Expr::from(
        Func::cust("nullif")
            .arg(Expr::col(("picked", "revision")))
            .arg(""),
    )
    .cast_as("integer");
    Query::select()
        .expr_as(text("topic_id"), "topic_id")
        .expr_as(text("created_at"), "created_at")
        .expr_as(text("basis"), "basis")
        .column("verified")
        .expr_as(text("valid_until"), "valid_until")
        .columns(["evidence_sha256", "evidence_withdrawn"])
        .from_as(("private", "passport_attestations"), "a")
        .join_subquery(
            JoinType::InnerJoin,
            picked,
            "picked",
            Expr::col(("a", "topic_id"))
                .equals(("picked", "topic"))
                .and(Expr::col(("a", "version")).eq(revision)),
        )
        .limit(251)
        .take()
}
pub(in crate::invoice_repository) fn signatures(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 2]> =
        LazyLock::new(|| [versions_query(), events_query(&[], vec![])].map(|q| statement(&q).0.0));
    static LIST: LazyLock<[&str; 2]> = LazyLock::new(|| [&SQL[0], &SQL[1]]);
    match view {
        "passport_versions" => &LIST[..1],
        "passport_attestations" => &LIST[1..],
        _ => &[],
    }
}
pub(super) async fn versions(db: &mut PgConnection) -> Result<amendments::Versions> {
    let (s, a) = statement(&versions_query());
    amendments::reduce(db, sqlx::query_with(s, a), 250).await
}
pub(super) async fn events(
    db: &mut PgConnection,
    topics: &[String],
    numbers: Vec<Option<i32>>,
) -> Result<Vec<PgRow>> {
    let (s, a) = statement(&events_query(topics, numbers));
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
