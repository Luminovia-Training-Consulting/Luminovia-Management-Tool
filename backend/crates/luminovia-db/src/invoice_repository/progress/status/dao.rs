//! Read queries for a progress status snapshot.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{IntoArguments, PgConnection};

pub(super) fn decisions(version: i32) -> super::super::dao::Ordered {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("requirement"))
            .expr(Expr::col("accepted"))
            .expr(Expr::col("revision"))
            .from(("private", "progress_decisions"))
            .and_where(Expr::col("policy_version").eq(version))
            .order_by("requirement", sea_query::Order::Asc)
            .order_by("revision", sea_query::Order::Desc),
    );
    sqlx::query_with(sql, args.into_arguments())
}
pub(super) fn sessions<'a>(db: &'a mut PgConnection) -> super::super::dao::Rows<'a> {
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "starts_at")
        .expr_as(Expr::col(("s", "ends_at")).cast_as("text"), "ends_at")
        .expr_as(Expr::col(("a", "state")), "state")
        .expr_as(Expr::col(("a", "minutes")).cast_as("bigint"), "minutes")
        .expr_as(Expr::col(("a", "updated_at")).cast_as("text"), "updated_at")
        .from_as(("private", "progress_sessions"), "s")
        .join_as(
            sea_query::JoinType::LeftJoin,
            ("private", "progress_marks"),
            "a",
            Expr::col(("a", "session_id")).equals(("s", "id")),
        );
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch(db)
}

pub(super) fn completion<'a>(
    db: &'a mut PgConnection,
    competency: bool,
) -> super::super::dao::Rows<'a> {
    use sea_query::UnionType;
    let label = |value: &'static str| Expr::Constant(value.into());
    let null = || Expr::Constant(Option::<String>::None.into());
    let (sql, args) = statement(
        Query::select()
            .expr_as(label("quiz"), "kind")
            .expr_as(Expr::col("version").cast_as("int"), "rev")
            .expr_as(null().cast_as("text"), "data")
            .column("passed")
            .from(("private", "progress_quiz_attempts"))
            .union(
                UnionType::All,
                Query::select()
                    .expr(label("certificate"))
                    .expr(null())
                    .expr(Expr::col("revoked_at").cast_as("text"))
                    .expr(null())
                    .from(("private", "progress_certificates"))
                    .take(),
            )
            .union(
                UnionType::All,
                Query::select()
                    .expr(label("pin"))
                    .expr(Expr::col("revision").cast_as("int"))
                    .expr(null())
                    .expr(null())
                    .from(("private", "progress_framework"))
                    .and_where(Expr::val(competency))
                    .take(),
            )
            .union(
                UnionType::All,
                Query::select()
                    .expr(label("level"))
                    .expr(Expr::col("revision").cast_as("int"))
                    .expr(Expr::col("level_id").cast_as("text"))
                    .expr(null())
                    .from(("private", "progress_levels"))
                    .and_where(Expr::val(competency))
                    .take(),
            ),
    );
    sqlx::query_with(sql, args).fetch(db)
}
