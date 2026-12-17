use crate::{trigger_catalogue::signature_hash, trigger_verification::role_check};
use sea_query::extension::postgres::PgExpr;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};

fn trigger(table: &str, name: &str) -> SelectStatement {
    Query::select()
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val(table.to_owned()).cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).eq(name.to_owned()))
        .take()
}

fn trigger_hash() -> Expr {
    signature_hash(
        Func::cust("pg_catalog.pg_get_triggerdef")
            .arg(Expr::col(("t", "oid")))
            .into(),
    )
}

fn seal(worker: &str, hash: Expr) -> Expr {
    Expr::val(format!("native-cleanup-v1:{worker}:")).concatenate(hash)
}

pub(super) fn check(
    worker: &str,
    table: &str,
    name: &str,
    function_hash: &str,
    old_hash: &str,
) -> String {
    let oid = Expr::col(("t", "tgfoid"));
    let body = signature_hash(
        Func::cust("pg_catalog.pg_get_functiondef")
            .arg(oid.clone())
            .into(),
    );
    let comment = Expr::from(
        Func::cust("pg_catalog.obj_description")
            .arg(Expr::col(("t", "oid")))
            .arg("pg_trigger"),
    );
    let hash = trigger_hash();
    let verified = trigger(table, name)
        .expr(1)
        .and_where(oid.eq(Expr::val(format!("private.{name}()")).cast_as("regprocedure")))
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(body.eq(function_hash.to_owned()))
        .and_where(
            comment
                .clone()
                .is_null()
                .and(hash.clone().eq(old_hash.to_owned()))
                .or(comment.eq(seal(worker, hash))),
        )
        .take();
    role_check(worker, Expr::exists(verified))
}

pub(super) fn comment(worker: &str, table: &str, name: &str) -> String {
    trigger(table, name)
        .expr(
            Func::cust("pg_catalog.format")
                .arg(format!("comment on trigger {name} on {table} is %L"))
                .arg(seal(worker, trigger_hash())),
        )
        .to_string(PostgresQueryBuilder)
}
