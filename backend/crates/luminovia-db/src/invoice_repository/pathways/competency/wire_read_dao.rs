use crate::invoice_repository::{builder, ordered_rows};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn pin_revision(
    db: &mut PgConnection,
) -> Result<Option<i32>, super::super::super::ReadError> {
    let (sql, args) = builder::statement(
        Query::select()
            .expr(Expr::col("revision").cast_as("int"))
            .from(("private", "paths_pins")),
    );
    ordered_rows::number(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn current_revisions(
    db: &mut PgConnection,
    revision: i32,
) -> Result<Vec<sqlx::postgres::PgRow>, super::super::super::ReadError> {
    use sea_query::{ExprTrait, Order};
    let (sql, args) = builder::statement(
        Query::select()
            .expr(Expr::col(("d", "competency_id")).cast_as("text"))
            .expr(Expr::col(("d", "revision")).cast_as("int"))
            .from_as(("private", "paths_decisions"), "d")
            .and_where(Expr::col(("d", "pin_revision")).eq(revision))
            .order_by(("d", "competency_id"), Order::Asc)
            .order_by(("d", "revision"), Order::Desc),
    );
    ordered_rows::first(db, sqlx::query_with(sql, args)).await
}

use sea_query::{Func, JoinType, Order, extension::postgres::PgExpr};
use sqlx::{Error, postgres::PgRow};
fn definition_match() -> Expr {
    Expr::col(("d", "framework_id"))
        .equals(("p", "framework_id"))
        .and(Expr::col(("d", "revision")).equals(("p", "framework_revision")))
}

pub(super) async fn pin(db: &mut PgConnection, revision: i32) -> Result<Option<PgRow>, Error> {
    let (sql, args) = builder::statement(
        Query::select()
            .expr_as(Expr::col(("p", "revision")).cast_as("int"), "revision")
            .expr_as(
                Expr::col(("p", "framework_id")).cast_as("text"),
                "framework_id",
            )
            .expr_as(
                Expr::col(("p", "framework_revision")).cast_as("int"),
                "framework_revision",
            )
            .expr_as(Expr::col(("d", "content")).cast_as("text"), "content")
            .from_as(("private", "paths_pins"), "p")
            .join_as(
                JoinType::LeftJoin,
                ("private", "paths_definitions"),
                "d",
                definition_match(),
            )
            .and_where(Expr::col(("p", "revision")).eq(revision)),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn options(db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
    let (sql, args) = builder::statement(
        Query::select()
            .expr_as(Expr::col(("h", "id")).cast_as("text"), "id")
            .expr_as(Expr::col(("h", "revision")).cast_as("int"), "revision")
            .column(("h", "archived"))
            .expr_as(Expr::col(("d", "content")).cast_as("text"), "content")
            .from_as(("private", "paths_frameworks"), "h")
            .join_as(
                JoinType::InnerJoin,
                ("private", "paths_definitions"),
                "d",
                Expr::col(("d", "framework_id"))
                    .equals(("h", "id"))
                    .and(Expr::col(("d", "revision")).equals(("h", "revision"))),
            )
            .order_by_expr(
                Expr::col(("d", "content")).cast_json_field("title"),
                Order::Asc,
            )
            .order_by(("h", "id"), Order::Asc),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn decisions(db: &mut PgConnection, offset: u64) -> Result<Vec<PgRow>, Error> {
    let mut q = Query::select();
    for column in ["pin_revision", "revision", "quiz_version"] {
        q.expr_as(Expr::col(("x", column)).cast_as("int"), column);
    }
    for column in [
        "competency_id",
        "level_id",
        "created_at",
        "assignment_evidence",
        "text_exam_evidence",
        "quiz_id",
        "score",
    ] {
        q.expr_as(Expr::col(("x", column)).cast_as("text"), column);
    }
    let (sql, args) = builder::statement(
        q.column(("x", "evidence_note"))
            .expr_as(
                Expr::col(("p", "framework_id")).cast_as("text"),
                "framework_id",
            )
            .expr_as(
                Expr::col(("p", "framework_revision")).cast_as("int"),
                "framework_revision",
            )
            .from_as(("private", "paths_decisions"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("private", "paths_pins"),
                "p",
                Expr::col(("p", "revision")).equals(("x", "pin_revision")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "paths_definitions"),
                "d",
                definition_match(),
            )
            .order_by(("x", "created_at"), Order::Desc)
            .order_by(("x", "pin_revision"), Order::Desc)
            .order_by(("x", "competency_id"), Order::Asc)
            .order_by(("x", "revision"), Order::Desc)
            .limit(51)
            .offset(offset),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn definitions(
    db: &mut PgConnection,
    keys: std::collections::HashSet<(String, i32)>,
) -> Result<Vec<(String, i32, String)>, Error> {
    let (ids, revisions): (Vec<_>, Vec<_>) = keys.into_iter().unzip();
    let wanted = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "framework_id",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(revisions).cast_as("int[]")),
            "revision",
        )
        .take();
    let (sql, args) = builder::statement(
        Query::select()
            .expr(Expr::col(("d", "framework_id")).cast_as("text"))
            .expr(Expr::col(("d", "revision")).cast_as("int"))
            .expr(Expr::col(("d", "content")).cast_as("text"))
            .from_as(("private", "paths_definitions"), "d")
            .join_subquery(
                JoinType::InnerJoin,
                wanted,
                "wanted",
                Expr::col(("wanted", "framework_id"))
                    .equals(("d", "framework_id"))
                    .and(Expr::col(("wanted", "revision")).equals(("d", "revision"))),
            ),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
