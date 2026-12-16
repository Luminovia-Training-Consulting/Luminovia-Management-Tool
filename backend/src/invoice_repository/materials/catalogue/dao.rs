use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError, amendments,
    builder::{statement, text, uuid, uuid_set},
    ordered_rows,
};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};
use std::sync::LazyLock;
pub(super) async fn links(
    db: &mut PgConnection,
    run: &str,
    source: &str,
    refs: &[String],
) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("s", "id")).cast_as("text"))
            .expr(Expr::col(("d", "id")).cast_as("text"))
            .from_as(("private", "materials_resources"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "materials_resources"),
                "d",
                Expr::col(("d", "version_id"))
                    .equals(("s", "version_id"))
                    .and(Expr::col(("d", "run_id")).eq(uuid(run))),
            )
            .and_where(Expr::col(("s", "run_id")).eq(uuid(source)))
            .and_where(
                Expr::col(("s", "id")).eq(sea_query::extension::postgres::PgFunc::any(
                    Expr::val(refs.to_vec()).cast_as("text[]").cast_as("uuid[]"),
                )),
            )
            .order_by(("s", "id"), Order::Asc)
            .order_by(("d", "id"), Order::Asc),
    );
    ordered_rows::first(db, sqlx::query_with(sql, args)).await
}
fn heads(ids: &[&str]) -> SelectStatement {
    Query::select()
        .expr(text("id"))
        .column("version")
        .from(("private", "materials_source_versions"))
        .and_where(uuid_set("id", ids))
        .limit(MAX_PAYMENTS as u64 + 1)
        .take()
}
pub(super) async fn versions(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<amendments::Versions, ReadError> {
    let (sql, args) = statement(&heads(ids));
    amendments::reduce(db, sqlx::query_with(sql, args), ids.len()).await
}
fn payload_query(ids: &[&str], versions: &[i32]) -> SelectStatement {
    let runs = ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let indices = (0..runs.len() as i32).collect::<Vec<_>>();
    let picked = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(runs).cast_as("text[]").cast_as("uuid[]")),
            "run",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(versions.to_vec()).cast_as("integer[]")),
            "revision",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(indices).cast_as("integer[]")),
            "position_index",
        )
        .take();
    Query::select()
        .expr_as(text("id"), "id")
        .columns(["title", "version"])
        .expr_as(text("content"), "content")
        .from_as(("private", "materials_source_payload"), "s")
        .join_subquery(
            JoinType::InnerJoin,
            picked,
            "p",
            Expr::col(("s", "id"))
                .equals(("p", "run"))
                .and(Expr::col(("s", "version")).equals(("p", "revision"))),
        )
        .order_by(("p", "position_index"), Order::Asc)
        .limit(9)
        .take()
}
pub(super) async fn payloads(
    db: &mut PgConnection,
    ids: &[&str],
    versions: &[i32],
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&payload_query(ids, versions));
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn sources(
    db: &mut PgConnection,
    after: Option<&(String, String)>,
    limit: u64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut q = Query::select()
        .expr(text("id"))
        .column("title")
        .from_as(("private", "materials_source_scope"), "s")
        .and_where(Expr::col("published_content").eq(true))
        .take();
    if let Some((id, title)) = after {
        q.and_where(
            Expr::tuple([Expr::col("title"), Expr::col("id")])
                .gt(Expr::tuple([Expr::val(title.clone()), uuid(id)])),
        );
    }
    let (sql, args) = statement(
        q.order_by("title", Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit(limit),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(in crate::invoice_repository) fn signatures(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 2]> =
        LazyLock::new(|| [heads(&[]), payload_query(&[], &[])].map(|q| statement(&q).0.0));
    static LIST: LazyLock<[&str; 4]> = LazyLock::new(|| {
        [
            super::SOURCE_VERSIONS,
            &SQL[0],
            super::SOURCE_PAYLOAD,
            &SQL[1],
        ]
    });
    match view {
        "materials_source_versions" => &LIST[..2],
        "materials_source_payload" => &LIST[2..],
        _ => &[],
    }
}
