//! Historical psql transport only. The caller validates the installation UUID
//! before rendering this fixed plan. The quota reader counts seats and bytes.
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query,
    SelectStatement, UnionType, WithQuery, extension::postgres::PgExpr,
};

fn snapshot(name: &'static str, rows: &mut SelectStatement) -> CommonTableExpression {
    let mut cte = CommonTableExpression::new();
    cte.table_name(name).materialized(true).query(rows.take());
    cte
}

fn seats(id: &str) -> WithQuery {
    let roles = Query::select()
        .column("user_id")
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").equals(("u", "id")))
        .take();
    let holders = snapshot(
        "holders",
        Query::select()
            .column(("u", "id"))
            .expr_as(Func::lower(Expr::col(("u", "email"))), "email")
            .column(("u", "created_at"))
            .from_as(("auth", "users"), "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("u", "id")),
            )
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::exists(roles)),
    );
    // Generate one anonymous token per reservation before either join.
    // Multiple accounts matching an email must not inflate the seat count.
    let requests = snapshot(
        "requests",
        Query::select()
            .expr_as(Func::cust("pg_catalog.gen_random_uuid"), "token")
            .columns(["user_id", "email", "created_at"])
            .from(("private", "academy_account_requests"))
            .and_where(Expr::col("installation_id").eq(Expr::val(id.to_owned()).cast_as("uuid")))
            .and_where(Expr::col("status").is_in(["reserved", "cleanup"])),
    );
    // Never return account IDs or addresses. Keep both timestamps for the
    // Rust reader to decide whether an account covers an unbound reservation.
    let marker = Func::cust("pg_catalog.json_build_array").args([
        Expr::val("r"),
        Expr::col(("q", "token")),
        Expr::col(("q", "user_id")).is_not_null(),
        Expr::col(("by_id", "id")).is_not_null(),
        Expr::col(("by_mail", "id")).is_not_null(),
        Expr::col(("by_mail", "created_at")),
        Expr::col(("q", "created_at")),
    ]);
    let pending = Query::select()
        .expr(Expr::from(marker).cast_as("text"))
        .from_as("requests", "q")
        .join_as(
            JoinType::LeftJoin,
            "holders",
            "by_id",
            Expr::col(("by_id", "id")).equals(("q", "user_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "holders",
            "by_mail",
            Expr::col(("by_mail", "email")).equals(("q", "email")),
        )
        .take();
    let counts = Query::select()
        .expr(Expr::val("h"))
        .from("holders")
        .union(UnionType::All, pending)
        .take();
    let mut query = WithQuery::new();
    query.cte(holders).cte(requests).query(counts);
    query
}

pub(super) fn capacity(id: &str) -> String {
    let bytes = Query::select()
        .expr(Expr::val("s").concatenate(Expr::col("size_bytes").cast_as("text")))
        .from(("public", "document_versions"))
        .to_string(PostgresQueryBuilder);
    let counts = seats(id).to_string(PostgresQueryBuilder);
    let end = Query::select()
        .expr(Expr::val("capacity-end"))
        .to_string(PostgresQueryBuilder);
    format!("{bytes};\n{counts};\n{end};")
}
