//! Both installers must discover the same keys, without granting access to
//! credential material or to unrelated foreign-key columns.
use super::super::locks::{self, Scope};
use super::{Family, relations};
use sea_query::{
    BinOper, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
    WithClause,
    extension::postgres::{PgBinOper, PgFunc},
};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn reg(name: &'static str) -> Expr {
    Expr::val(name).cast_as("regclass")
}
pub(super) fn root() -> Expr {
    c("t", "id").in_subquery(Query::select().column("id").from("roots").take())
}
fn constrained(relation: &'static str, columns: &'static str, kind: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_constraint"), "k")
            .and_where(c("k", relation).equals(("t", "id")))
            .and_where(kind)
            .and_where(c("a", "attnum").eq(PgFunc::any(c("k", columns))))
            .take(),
    )
}
fn fields(family: Family) -> SelectStatement {
    let kind = || c("k", "contype");
    let child = constrained(
        "conrelid",
        "conkey",
        kind().eq("f").and(
            c("k", "confrelid").in_subquery(Query::select().column("id").from("roots").take()),
        ),
    );
    let referenced = constrained("confrelid", "confkey", kind().eq("f"));
    let id = || c("t", "id");
    let name = || c("a", "attname");
    let source = match family {
        Family::Platform => constrained("conrelid", "conkey", kind().is_in(["p", "f"])).or(id()
            .eq(reg("private.organisation_contract_files"))
            .and(name().eq("retained_at"))),
        Family::Other => constrained("conrelid", "conkey", kind().eq("p"))
            .or(id()
                .is_in(
                    [
                        "private.notification_email_outbox",
                        "private.notification_push_outbox",
                    ]
                    .map(reg),
                )
                .and(name().eq("state")))
            .or(id()
                .eq(reg("private.course_resources"))
                .and(name().eq("removed_at")))
            .or(id()
                .eq(reg("public.notifications"))
                .and(name().is_in(["kind", "resource_id"]))),
    };
    Query::select().columns([("t","id"),("a","attname")]).from_as("targets","t")
        .join_as(JoinType::InnerJoin,("pg_catalog","pg_attribute"),"a",c("a","attrelid").equals(("t","id")))
        .and_where(c("a","attnum").gt(0)).and_where(c("a","attisdropped").not())
        .and_where(child.or(root().and(source.or(referenced))))
        .and_where(name().binary(PgBinOper::RegexCaseInsensitive,"(password|credential|secret|token_hash|nonce_hash|hint_hash|private_key|ciphertext)").not())
        .take()
}
fn projections() -> SelectStatement {
    // The pinned SeaQuery release lacks per-aggregate ordering.
    let delimiter = Expr::val(",").binary(BinOper::Custom("ORDER BY"), Expr::col("attname"));
    let columns = Func::cust("pg_catalog.string_agg")
        .arg(Func::cust("pg_catalog.quote_ident").arg(Expr::col("attname")))
        .arg(delimiter);
    Query::select()
        .column("id")
        .expr_as(columns, "cols")
        .from("fields")
        .group_by_col("id")
        .take()
}
pub(super) fn catalogue(family: Family) -> WithClause {
    let mut clause = match family {
        Family::Other => locks::catalogue(relations::OTHER, Scope::Other),
        Family::Platform => locks::catalogue(relations::PLATFORM, Scope::All),
    };
    for (name, query) in [("fields", fields(family)), ("projections", projections())] {
        let mut cte = CommonTableExpression::new();
        cte.table_name(name).query(query);
        clause.cte(cte);
    }
    clause
}
