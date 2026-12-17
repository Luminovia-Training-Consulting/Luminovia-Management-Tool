use sea_query::extension::postgres::PgExpr;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query,
    SelectStatement, UnionType, WithClause,
};
use std::io::{self, Write};

fn relation_privilege(worker: &str, table: &'static str, privilege: &'static str) -> Expr {
    Func::cust("pg_catalog.has_table_privilege")
        .arg(worker)
        .arg(table)
        .arg(privilege)
        .into()
}

fn inventory(reviewer: &str, worker: &str) -> SelectStatement {
    let active_target = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "deletion_account_target"), "t")
        .and_where(
            Expr::col(("t", "id"))
                .cast_as("text")
                .eq(Func::cust("pg_catalog.current_setting")
                    .arg("luminovia.removal_account")
                    .arg(true)),
        )
        .take();
    let primary_key = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_constraint"), "k")
        .and_where(Expr::col(("k", "conrelid")).equals(("c", "oid")))
        .and_where(Expr::col(("k", "contype")).eq("p"))
        .take();
    let guard = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_trigger"), "g")
        .and_where(Expr::col(("g", "tgrelid")).equals(("c", "oid")))
        .and_where(Expr::col(("g", "tgisinternal")).not())
        .and_where(Expr::col(("g", "tgenabled")).is_in(["O", "A"]))
        .and_where(Expr::col(("g", "tgtype")).bit_and(31).eq(31))
        .and_where(
            Expr::col(("g", "tgfoid"))
                .eq(Expr::val("private.guard_permanent_deletion()").cast_as("regprocedure")),
        )
        .take();
    let docs_column = Expr::col(("c", "oid")).eq(Expr::val("public.documents").cast_as("regclass"));
    let docs_privilege: Expr = Func::cust("pg_catalog.has_column_privilege")
        .arg(worker)
        .arg(Expr::col(("v", "oid")))
        .arg("current_version_id")
        .arg("UPDATE")
        .into();
    Query::select()
        .expr_as(
            Expr::col(("n", "nspname"))
                .cast_as("text")
                .concatenate(".")
                .concatenate(Expr::col(("c", "relname")).cast_as("text")),
            "relation",
        )
        .from_as(("pg_catalog", "pg_class"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals(("c", "relnamespace")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_class"),
            "v",
            Expr::col(("v", "relname"))
                .eq(Expr::val("removal_").concatenate(Expr::col(("c", "oid")).cast_as("text")))
                .and(
                    Expr::col(("v", "relnamespace"))
                        .eq(Expr::val("private").cast_as("regnamespace")),
                ),
        )
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(Expr::custom_keyword("SESSION_USER").is_in([reviewer, worker]))
        .and_where(Expr::exists(active_target))
        .and_where(Expr::col(("n", "nspname")).is_in(["private", "public"]))
        .and_where(Expr::col(("c", "relkind")).is_in(["r", "p"]))
        .and_where(Expr::col(("v", "relkind")).eq("v"))
        .and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(worker)
                .arg(Expr::col(("v", "oid")))
                .arg("SELECT")
                .into(),
        )
        .and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(worker)
                .arg(Expr::col(("v", "oid")))
                .arg("DELETE")
                .into(),
        )
        .and_where(Expr::case(docs_column, docs_privilege).finally(true).into())
        .and_where(Expr::exists(primary_key))
        .and_where(Expr::exists(guard))
        .take()
}

fn generated_roots(worker: &str, predicate: &str) -> SelectStatement {
    let root = |relation: &'static str, keys: &'static str, target: &'static str| {
        Query::select()
            .expr(Expr::val(relation).cast_as("regclass"))
            .expr(Expr::val(keys))
            .expr(Expr::val(target))
            .take()
    };
    let roots = root("public.profiles", "id", "x.id")
        .union(
            UnionType::All,
            root("public.user_roles", "user_id,role", "x.user_id"),
        )
        .take();
    let trigger = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_trigger"), "g")
        .and_where(Expr::col(("g", "tgrelid")).equals(("roots", "id")))
        .and_where(Expr::col(("g", "tgisinternal")).not())
        .and_where(Expr::col(("g", "tgenabled")).is_in(["O", "A"]))
        .and_where(Expr::col(("g", "tgtype")).bit_and(31).eq(31))
        .and_where(
            Expr::col(("g", "tgfoid"))
                .eq(Expr::val("private.guard_permanent_deletion()").cast_as("regprocedure")),
        )
        .take();
    let view_template = format!(
        r#"create or replace view private.removal_%1$s with(security_barrier=true) as
 select %2$s from %3$s x where {predicate}"#
    );
    let view_sql = Func::cust("pg_catalog.format")
        .arg(view_template)
        .arg(Expr::col(("roots", "id")).cast_as("oid"))
        .arg(Expr::col(("roots", "keys")))
        .arg(Expr::col(("roots", "id")))
        .arg(Expr::col(("roots", "target")))
        .arg(Expr::col(("roots", "id")).cast_as("text"));
    let revoke_sql = Func::cust("pg_catalog.format")
        .arg("revoke all on private.removal_%s from public,anon,authenticated,service_role")
        .arg(Expr::col(("roots", "id")).cast_as("oid"));
    let grant_sql = Func::cust("pg_catalog.format")
        .arg("grant select,delete on private.removal_%s to %I")
        .arg(Expr::col(("roots", "id")).cast_as("oid"))
        .arg(worker);
    let cte = CommonTableExpression::new()
        .table_name("roots")
        .columns(["id", "keys", "target"])
        .query(roots)
        .to_owned();
    Query::select()
        .expr(view_sql)
        .expr(revoke_sql)
        .expr(grant_sql)
        .from("roots")
        .and_where(Expr::exists(trigger))
        .order_by_expr(Expr::col(("roots", "id")).cast_as("oid"), Order::Asc)
        .with_cte(WithClause::new().cte(cte).to_owned())
        .take()
}

pub(super) fn install(out: &mut impl Write, reviewer: &str, worker: &str) -> io::Result<()> {
    let predicate = super::super::removal::targets::predicate(true);
    writeln!(
        out,
        "grant select on private.deletion_account_target,private.deletion_account_audit to \"{worker}\";"
    )?;

    let privilege = relation_privilege(worker, "auth.users", "DELETE,TRUNCATE")
        .not()
        .and(
            Expr::from(
                Func::cust("pg_catalog.has_any_column_privilege")
                    .arg(worker)
                    .arg("private.deletion_account_fence")
                    .arg("UPDATE"),
            )
            .not(),
        )
        .and(relation_privilege(worker, "public.profiles", "DELETE,TRUNCATE").not())
        .and(relation_privilege(worker, "public.user_roles", "DELETE,TRUNCATE").not());
    writeln!(
        out,
        "{};",
        crate::trigger_verification::role_check(worker, privilege)
    )?;

    let roots = generated_roots(worker, &predicate).to_string(PostgresQueryBuilder);
    writeln!(out, "{roots}\n\\gexec")?;

    let inventory = inventory(reviewer, worker).to_string(PostgresQueryBuilder);
    writeln!(
        out,
        "create or replace view private.removal_account_inventory with(security_barrier=true) as {inventory};"
    )?;
    writeln!(
        out,
        "revoke all on private.removal_account_inventory from public,anon,authenticated,service_role;"
    )?;
    writeln!(
        out,
        "grant select on private.removal_account_inventory to \"{reviewer}\",\"{worker}\";"
    )
}

#[test]
fn inventory_requires_a_primary_key_and_permanent_deletion_guard() {
    let sql = inventory("review_login", "worker_login").to_string(PostgresQueryBuilder);
    for marker in [
        "pg_constraint",
        "guard_permanent_deletion",
        "luminovia.removal_account",
        "current_version_id",
        "CURRENT_USER = SESSION_USER",
        "'DELETE'",
    ] {
        assert!(sql.as_str().contains(marker), "{sql}");
    }
}
