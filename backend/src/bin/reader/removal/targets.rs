//! Only catalogue identifiers and fixed DDL slots are substituted by PostgreSQL
//! format(). No request data is part of the installer template.
use super::{
    Expr, ExprTrait, Func, JoinType, PgBinOper, PostgresQueryBuilder, Query, SelectStatement, c,
    setting,
};
use sea_query::{Order, QueryBuilder, extension::postgres::PgExpr};

/// The caller joins pg_constraint as k. A missing primary key yields NULL.
/// Use the x qualifier for lateral references to avoid an outer column match.
pub(crate) fn primary_key(qualified: bool) -> Expr {
    // Preserve constraint order even when physical column order differs.
    let position = || {
        Expr::from(
            Func::cust("pg_catalog.array_position")
                .arg(c("k", "conkey"))
                .arg(c("a", "attnum")),
        )
    };
    let key = Expr::from(Func::cust("pg_catalog.quote_ident").arg(c("a", "attname")));
    let key = if qualified {
        Expr::val("x.").concatenate(key)
    } else {
        key
    };
    let ordered = Query::select()
        .expr_as(key, "key")
        .from_as(("pg_catalog", "pg_attribute"), "a")
        .and_where(c("a", "attrelid").equals(("k", "conrelid")))
        .and_where(position().is_not_null())
        .order_by_expr(position(), Order::Asc)
        .take();
    let keys = Query::select()
        .expr(
            Func::cust("pg_catalog.string_agg")
                .arg(c("parts", "key"))
                .arg(","),
        )
        .from_subquery(ordered, "parts")
        .take();
    Expr::SubQuery(None, Box::new(keys.into()))
}

fn catalogue(reviewer: &str) -> SelectStatement {
    let trigger = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_trigger"), "g")
        .and_where(c("g", "tgrelid").equals(("c", "oid")))
        .and_where(c("g", "tgisinternal").not())
        .and_where(c("g", "tgenabled").is_in(["O", "A"]))
        .and_where(
            c("g", "tgfoid")
                .eq(Expr::val("private.guard_permanent_deletion()").cast_as("regprocedure")),
        )
        .take();
    let lock = Func::cust("pg_catalog.to_regclass")
        .arg(Expr::val("private.deletion_lock_").concatenate(c("c", "oid").cast_as("text")));
    Query::select()
        .column(("c", "oid"))
        .expr_as(c("c", "oid").cast_as("regclass"), "rel")
        .expr_as(
            c("n", "nspname")
                .concatenate(".")
                .concatenate(c("c", "relname")),
            "label",
        )
        .expr_as(
            c("c", "oid").eq(Expr::val("public.documents").cast_as("regclass")),
            "documents",
        )
        .expr_as(primary_key(false), "keys")
        .from_as(("pg_catalog", "pg_class"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            c("n", "oid").equals(("c", "relnamespace")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_constraint"),
            "k",
            c("k", "conrelid")
                .equals(("c", "oid"))
                .and(c("k", "contype").eq("p")),
        )
        .and_where(c("n", "nspname").is_in(["private", "public"]))
        .and_where(c("c", "relkind").is_in(["r", "p"]))
        .and_where(c("c", "relname").binary(PgBinOper::Regex, "^[a-z][a-z0-9_]*$"))
        .and_where(
            c("c", "relname")
                .binary(PgBinOper::Regex, "^(deletion_|removal_)")
                .not(),
        )
        .and_where(c("c", "relname").is_not_in([
            "payment_records",
            "profiles",
            "user_roles",
            "audit_events",
            "installation_identity",
        ]))
        .and_where(Expr::exists(trigger))
        .and_where(
            Func::cust("pg_catalog.has_any_column_privilege")
                .arg(reviewer)
                .arg(c("c", "oid"))
                .arg("SELECT")
                .into(),
        )
        .and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(reviewer)
                .arg(lock)
                .arg("UPDATE")
                .into(),
        )
        .take()
}

pub(crate) fn predicate(account: bool) -> String {
    let keys = Query::select()
        .expr(
            Func::cust("pg_catalog.jsonb_array_elements_text").arg(
                Expr::from(
                    Func::cust("NULLIF")
                        .arg(setting("private.removal_keys"))
                        .arg(""),
                )
                .cast_as("jsonb"),
            ),
        )
        .take();
    let scope = Query::select()
        .expr(1)
        .from_function(
            Func::cust("pg_catalog.jsonb_array_elements").arg(c("o", "scope")),
            "e",
        )
        .and_where(
            Expr::col("e")
                .cast_json_field("table")
                .eq(Expr::custom_keyword("%5$L")),
        )
        .take();
    let mut op = Query::select();
    op.expr(1)
        .from_as(("private", "removal_operations"), "o")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_permits"),
            "p",
            c("p", "operation_id")
                .equals(("o", "id"))
                .and(c("p", "actor_id").equals(("o", "actor_id"))),
        )
        .and_where(c("o", "status").is_in(["pending", "failed"]))
        .and_where(c("o", "applied").not())
        .and_where(c("p", "expires_at").gt(Func::cust("pg_catalog.clock_timestamp")))
        .and_where(
            c("o", "id")
                .cast_as("text")
                .eq(setting("private.deletion_operation")),
        )
        .and_where(
            c("p", "id")
                .cast_as("text")
                .eq(setting("private.deletion_permit")),
        )
        .and_where(Expr::exists(scope));
    if account {
        let snapshot = |key| c("plan", "snapshot").get_json_field(key);
        op.join_as(
            JoinType::InnerJoin,
            ("private", "deletion_plans"),
            "plan",
            c("plan", "id")
                .equals(("o", "plan_id"))
                .and(c("plan", "actor_id").equals(("o", "actor_id")))
                .and(c("plan", "target_id").equals(("o", "target_id")))
                .and(c("plan", "kind").equals(("o", "kind"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_account_target"),
            "a",
            c("a", "id").equals(("o", "target_id")),
        )
        .and_where(c("o", "kind").eq("account"))
        .and_where(c("o", "target_id").eq(Expr::custom_keyword("%4$s")))
        .and_where(
            c("o", "target_id")
                .cast_as("text")
                .eq(setting("luminovia.removal_account")),
        )
        .and_where(snapshot("scope").equals(("o", "scope")))
        .and_where(snapshot("blockers").eq(Expr::val("[]").cast_as("jsonb")))
        .and_where(
            snapshot("hashes")
                .cast_json_field("auth.users")
                .binary(PgBinOper::Regex, "^[0-9a-f]{64}$"),
        );
    }
    let row = Expr::from(Func::cust("ROW").arg(Expr::custom_keyword("%2$s"))).cast_as("text");
    let mut out = String::new();
    PostgresQueryBuilder.prepare_expr(&row.in_subquery(keys).and(Expr::exists(op)), &mut out);
    out
}

pub(super) fn statement(reviewer: &str, worker: &str) -> String {
    let template = format!(
        "create or replace view private.removal_%1$s with(security_barrier=true) as select %2$s%3$s from %4$s x where {} %6$s",
        predicate(false)
    );
    let field = |key| c("targets", key);
    let doc = |value: &str| -> Expr {
        Expr::case(field("documents"), value.to_owned())
            .finally("")
            .into()
    };
    let format = |pattern: &str| {
        Func::cust("pg_catalog.format")
            .arg(pattern.to_owned())
            .arg(field("oid"))
    };
    Query::select()
        .expr(
            format(&template)
                .arg(field("keys"))
                .arg(doc(",current_version_id"))
                .arg(field("rel"))
                .arg(field("label"))
                .arg(doc("with local check option")),
        )
        .expr(format(
            "revoke all on private.removal_%s from public,anon,authenticated,service_role",
        ))
        .expr(format("grant select,delete on private.removal_%s to %I").arg(worker))
        .expr(Expr::case(
            field("documents"),
            format("grant update(current_version_id) on private.removal_%s to %I").arg(worker),
        ))
        .from_subquery(catalogue(reviewer), "targets")
        .order_by(("targets", "oid"), Order::Asc)
        .to_string(PostgresQueryBuilder)
}

#[cfg(test)]
mod tests {
    use super::{PostgresQueryBuilder, catalogue, predicate};
    #[test]
    fn only_guarded_keyed_relations_with_lock_access_are_exposed() {
        let sql = catalogue("review_login").to_string(PostgresQueryBuilder);
        for term in [
            "pg_catalog.array_position",
            "pg_catalog.quote_ident",
            "ORDER BY",
            "private.guard_permanent_deletion()",
            "private.deletion_lock_",
            "pg_catalog.has_any_column_privilege",
            "pg_catalog.has_table_privilege",
            "payment_records",
            "installation_identity",
        ] {
            assert!(sql.contains(term), "{term} missing from {sql}");
        }
    }

    #[test]
    fn account_targets_also_require_plan_digest_and_pinned_target() {
        for account in [false, true] {
            let sql = predicate(account);
            for term in [
                "private.removal_keys",
                "private.deletion_operation",
                "private.deletion_permit",
                "pg_catalog.clock_timestamp()",
                "%5$L",
            ] {
                assert!(sql.contains(term), "{term} missing from {sql}");
            }
            for term in [
                "%4$s",
                "luminovia.removal_account",
                "deletion_account_target",
                "auth.users",
                "blockers",
                "^[0-9a-f]{64}$",
            ] {
                assert_eq!(sql.contains(term), account, "{term} in {sql}");
            }
        }
    }
}
