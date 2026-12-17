//! Only a single matching operation may be recorded for a plan request.
use crate::commands::{path, setting_uuid, uid};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
    extension::postgres::{PgBinOper, PgExpr},
};

fn source(table: &'static str) -> SelectStatement {
    Query::select()
        .columns([
            "actor_id",
            "request_id",
            "request_digest",
            "operation_receipts",
        ])
        .from_as(("private", table), "r")
        .take()
}
pub(super) fn visible(login: &str) -> SelectStatement {
    let internal = Query::select()
        .expr(1)
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    let manager = Query::select()
        .expr(1)
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "id")).eq(uid()))
        .and_where(Expr::col(("u", "role")).is_in(["owner", "admin", "management"]))
        .take();
    source("platform_json_plan_receipts")
        .and_where(
            Expr::custom_keyword("SESSION_USER").eq(Expr::val(login.to_owned()).cast_as("name")),
        )
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(Expr::col("actor_id").eq(uid()))
        .and_where(path().eq("/rpc/platform_json_plan"))
        .and_where(Expr::col("request_id").eq(setting_uuid("luminovia.delete_plan_request")))
        .and_where(Expr::exists(internal))
        .and_where(Expr::exists(manager))
        .take()
}
pub(super) fn record() -> SelectStatement {
    let receipts = || Expr::col(("r", "operation_receipts"));
    let first = || receipts().get_json_field(0);
    let field = |key| first().cast_json_field(key);
    let operation = Query::select()
        .expr(1)
        .from_as(("private", "deletion_operations"), "o")
        .and_where(Expr::col(("o", "actor_id")).eq(uid()))
        .and_where(
            Expr::col(("o", "request_id")).eq(setting_uuid("luminovia.delete_plan_operation")),
        )
        .and_where(
            Expr::col(("o", "id"))
                .cast_as("text")
                .eq(field("operation_id")),
        )
        .and_where(
            Expr::col(("o", "target_id"))
                .cast_as("text")
                .eq(field("id")),
        )
        .take();
    let allowed = Expr::val(
        ["id", "revision", "operation_id"]
            .map(String::from)
            .to_vec(),
    )
    .cast_as("text[]");
    source("deletion_plan_receipts")
        .and_where(
            Func::cust("pg_catalog.octet_length")
                .arg(Expr::col("request_digest"))
                .eq(32),
        )
        .and_where(
            Func::cust("pg_catalog.jsonb_typeof")
                .arg(receipts())
                .eq("array"),
        )
        .and_where(
            Func::cust("pg_catalog.jsonb_array_length")
                .arg(receipts())
                .eq(1),
        )
        .and_where(
            Func::cust("pg_catalog.jsonb_typeof")
                .arg(first())
                .eq("object"),
        )
        .and_where(first().sub(allowed).eq(Expr::val("{}").cast_as("jsonb")))
        .and_where(field("revision").binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
        .and_where(Expr::exists(operation))
        .take()
}
