//! Offline schema owner only. Dynamic names originate in pg_catalog.
//! Keep the reader's exact one-row overflow and missing-key behavior.
use crate::{
    commands::{setting, uid},
    removal::targets::primary_key,
    statement_digest::signature_hash,
};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query,
    QueryBuilder, SelectStatement, UnionType, WithClause,
};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

fn constraints() -> SelectStatement {
    let att = |alias, rel, keys| {
        c(alias, "attrelid").equals(("f", rel)).and(
            Func::cust("pg_catalog.array_position")
                .arg(c("f", keys))
                .arg(c(alias, "attnum"))
                .eq(1),
        )
    };
    Query::select()
        .columns([("f", "oid"), ("f", "conrelid"), ("src", "attname")])
        .expr_as(primary_key(true), "cols")
        .from_as(("pg_catalog", "pg_constraint"), "f")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_attribute"),
            "src",
            att("src", "conrelid", "conkey"),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_attribute"),
            "dst",
            att("dst", "confrelid", "confkey").and(c("dst", "attname").eq("id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("pg_catalog", "pg_constraint"),
            "k",
            c("k", "conrelid")
                .equals(("f", "conrelid"))
                .and(c("k", "contype").eq("p")),
        )
        .and_where(c("f", "contype").eq("f"))
        .and_where(c("f", "confrelid").eq(Expr::val("auth.users").cast_as("regclass")))
        .and_where(
            c("f", "connamespace")
                .is_in(["public", "private"].map(|v| Expr::val(v).cast_as("regnamespace"))),
        )
        .and_where(
            Func::cust("pg_catalog.cardinality")
                .arg(c("f", "conkey"))
                .eq(1),
        )
        .and_where(c("f", "convalidated"))
        .and_where(c("src", "atttypid").eq(Expr::val("uuid").cast_as("regtype")))
        .order_by(("f", "oid"), Order::Asc)
        .take()
}

fn materialized(name: &'static str, query: SelectStatement) -> CommonTableExpression {
    let mut cte = CommonTableExpression::new();
    cte.table_name(name).materialized(true).query(query);
    cte
}

fn authorized(reviewer: &str, worker: &str) -> String {
    let session = |login: &str| {
        Expr::custom_keyword("SESSION_USER").eq(Expr::val(login.to_owned()).cast_as("name"))
    };
    let operation = Query::select()
        .column(("o", "target_id"))
        .from_as(("private", "removal_operations"), "o")
        .and_where(session(worker))
        .and_where(c("o", "kind").eq("account"))
        .and_where(c("o", "status").is_in(["pending", "failed"]))
        .take();
    let permitted = Query::select()
        .column(("a", "id"))
        .from_as(("private", "deletion_account_target"), "a")
        .and_where(session(reviewer))
        .union(UnionType::All, operation)
        .take();
    let target = Query::select()
        .column("id")
        .from("permitted")
        .and_where(Expr::col("id").ne(uid()))
        .and_where(
            Expr::col("id")
                .cast_as("text")
                .eq(setting("luminovia.removal_account")),
        )
        .take();
    let mut clause = WithClause::new();
    clause
        .cte(materialized("permitted", permitted))
        .cte(materialized("target", target));
    let mut sql = String::new();
    PostgresQueryBuilder.prepare_with_clause(&clause, &mut sql);
    sql
}

fn projection() -> String {
    let rows = Query::select()
        .expr_as(Expr::custom_keyword("%2$s"), "key_hash")
        .from_as("fk_source", "x")
        .and_where(Expr::custom_keyword("x.%4$I").equals(("t", "id")))
        .limit(50_001)
        .take();
    // SeaQuery quotes table identifiers. Substitute this fixed slot before
    // inserting only the catalogue regclass, never operator-supplied text.
    Query::select()
        .expr_as(c("t", "id"), "target")
        .expr_as(
            Expr::custom_keyword("%1$s").cast_as("bigint"),
            "constraint_id",
        )
        .column(("r", "key_hash"))
        .from_as("target", "t")
        .join_lateral(JoinType::LeftJoin, rows, "r", Expr::val(true))
        .to_string(PostgresQueryBuilder)
        .replace("\"fk_source\"", "%3$s")
}

pub(super) fn statement(reviewer: &str, worker: &str) -> String {
    let mut hash = String::new();
    let row = Expr::from(Func::cust("ROW").arg(Expr::custom_keyword("%s"))).cast_as("text");
    PostgresQueryBuilder.prepare_expr(&signature_hash(row), &mut hash);
    let key = Expr::case(c("refs", "cols").is_null(), "'unsupported'::text").finally(
        Func::cust("pg_catalog.format")
            .arg(hash)
            .arg(c("refs", "cols")),
    );
    let view = Func::cust("pg_catalog.format")
        .arg(projection())
        .arg(c("refs", "oid"))
        .arg(key)
        .arg(c("refs", "conrelid").cast_as("regclass"))
        .arg(c("refs", "attname"));
    let body = Func::cust("pg_catalog.string_agg")
        .arg(view)
        .arg(" union all ");
    Query::select().expr(Func::cust("pg_catalog.format")
        .arg("create or replace view private.removal_account_references with(security_barrier=true) as %s %s")
        .arg(authorized(reviewer,worker)).arg(body))
        .from_subquery(constraints(),"refs").to_string(PostgresQueryBuilder)
}

#[cfg(test)]
mod tests {
    use super::{projection, statement};
    #[test]
    fn empty_constraints_retain_a_marker_and_missing_keys_block_removal() {
        let sql = projection();
        assert!(sql.contains("LEFT JOIN LATERAL"));
        assert!(sql.contains("LIMIT 50001"));
        assert!(sql.contains("FROM %3$s"));
        assert!(!sql.contains("fk_source"));
        let ddl = statement("review_login", "remove_login");
        for pin in [
            "unsupported",
            "auth.users",
            "convalidated",
            "luminovia.removal_account",
            "auth.uid()",
            "pg_catalog.sha256",
            "%4$I",
        ] {
            assert!(ddl.contains(pin), "{pin}");
        }
    }
}
