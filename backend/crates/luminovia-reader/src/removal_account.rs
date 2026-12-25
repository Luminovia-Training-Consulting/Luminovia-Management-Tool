//! Only expose hashes of primary keys directly referencing Auth. Empty
//! foreign keys still produce markers, missing constraints block removal.
use std::io::{self, Write};

mod references {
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
}
mod roots {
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
        let docs_column =
            Expr::col(("c", "oid")).eq(Expr::val("public.documents").cast_as("regclass"));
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
            .and_where(
                Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")),
            )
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
}
pub(super) fn install(out: &mut impl Write, reviewer: &str, worker: &str) -> io::Result<()> {
    roots::install(out, reviewer, worker)?;
    let references = references::statement(reviewer, worker);
    writeln!(
        out,
        r#"
{references}
\gexec
revoke all on private.removal_account_references from public,anon,authenticated,service_role;
grant select on private.removal_account_references to "{reviewer}","{worker}";
"#
    )
}
