//! Installer-only permissions for the caller-bound deletion worker.
//! Keep the original trigger handlers for every non-native writer.
use luminovia_backend::invoice_repository::removal::fence;
use std::io::{self, Write};

use crate::commands::setting;
use sea_query::extension::postgres::{PgExpr, PgFunc};
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, QueryBuilder};

mod verification {
    use crate::{trigger_catalogue::signature_hash, trigger_verification::role_check};
    use sea_query::extension::postgres::PgExpr;
    use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};

    fn trigger(table: &str, name: &str) -> SelectStatement {
        Query::select()
            .from_as(("pg_catalog", "pg_trigger"), "t")
            .and_where(
                Expr::col(("t", "tgrelid")).eq(Expr::val(table.to_owned()).cast_as("regclass")),
            )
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
}
mod views {
    use crate::commands::{setting, uid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn empty_json() -> Expr {
        Expr::val("[]").cast_as("jsonb")
    }

    pub(super) fn completion_guard(complete: Expr) -> SelectStatement {
        let permit = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_permits"), "p")
            .and_where(Expr::col(("p", "operation_id")).equals(("o", "id")))
            .and_where(Expr::col(("p", "actor_id")).equals(("o", "actor_id")))
            .and_where(
                Expr::col(("p", "id"))
                    .cast_as("text")
                    .eq(setting("private.deletion_permit")),
            )
            .and_where(Expr::col(("p", "expires_at")).gt(Func::cust("clock_timestamp")))
            .take();
        let plan = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_plans"), "plan")
            .and_where(Expr::col(("plan", "id")).equals(("o", "plan_id")))
            .and_where(Expr::col(("plan", "actor_id")).equals(("o", "actor_id")))
            .and_where(Expr::col(("plan", "kind")).equals(("o", "kind")))
            .and_where(Expr::col(("plan", "target_id")).equals(("o", "target_id")))
            .and_where(
                Expr::col(("plan", "snapshot"))
                    .binary(PgBinOper::GetJsonField, "blockers")
                    .eq(empty_json()),
            )
            .and_where(
                Expr::col(("o", "status"))
                    .is_in(["pending", "failed"])
                    .and(Expr::col(("o", "scope")).eq(
                        Expr::col(("plan", "snapshot")).binary(PgBinOper::GetJsonField, "scope"),
                    ))
                    .or(Expr::col(("o", "status"))
                        .eq("completed")
                        .and(Expr::col(("o", "completed_at")).is_not_null())
                        .and(Expr::col(("o", "scope")).eq(empty_json()))
                        .and(Expr::col(("o", "objects")).eq(empty_json()))),
            )
            .take();

        Query::select()
            .columns([
                ("o", "id"),
                ("o", "actor_id"),
                ("o", "plan_id"),
                ("o", "kind"),
                ("o", "target_id"),
                ("o", "applied"),
                ("o", "status"),
                ("o", "completed_at"),
                ("o", "objects"),
                ("o", "scope"),
            ])
            .from_as(("private", "removal_operations"), "o")
            .and_where(Expr::col(("o", "applied")))
            .and_where(Expr::col(("o", "actor_id")).eq(uid()))
            .and_where(
                Expr::col(("o", "id"))
                    .cast_as("text")
                    .eq(setting("private.deletion_operation")),
            )
            .and_where(complete)
            .and_where(Expr::exists(permit))
            .and_where(Expr::exists(plan))
            .take()
    }

    pub(super) fn completion() -> SelectStatement {
        Query::select()
            .columns([
                "id",
                "actor_id",
                "plan_id",
                "kind",
                "target_id",
                "applied",
                "status",
                "completed_at",
                "objects",
                "scope",
            ])
            .from(("private", "removal_completion_guard"))
            .and_where(Expr::col("status").is_in(["pending", "failed"]))
            .take()
    }

    pub(super) fn plans(complete: Expr) -> SelectStatement {
        let authorized = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "removal_operations"), "o")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_permits"),
                "perm",
                Expr::col(("perm", "operation_id"))
                    .equals(("o", "id"))
                    .and(Expr::col(("perm", "actor_id")).equals(("o", "actor_id")))
                    .and(Expr::col(("perm", "expires_at")).gt(Func::cust("clock_timestamp"))),
            )
            .and_where(
                Expr::col(("o", "id"))
                    .cast_as("text")
                    .eq(setting("private.deletion_operation")),
            )
            .and_where(
                Expr::col(("perm", "id"))
                    .cast_as("text")
                    .eq(setting("private.deletion_permit")),
            )
            .and_where(Expr::col(("o", "actor_id")).eq(uid()))
            .and_where(Expr::col(("o", "kind")).equals(("p", "kind")))
            .and_where(Expr::col(("o", "target_id")).equals(("p", "target_id")))
            .and_where(Expr::col(("o", "status")).eq("completed"))
            .and_where(Expr::col(("o", "applied")))
            .and_where(Expr::col(("o", "scope")).eq(empty_json()))
            .and_where(Expr::col(("o", "objects")).eq(empty_json()))
            .take();

        Query::select()
            .columns([
                ("p", "id"),
                ("p", "actor_id"),
                ("p", "kind"),
                ("p", "target_id"),
            ])
            .from_as(("private", "deletion_plans"), "p")
            .and_where(complete)
            .and_where(Expr::exists(authorized))
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn completion_requires_applied_plan_and_live_actor_permit() {
            let complete = Expr::val(true);
            let sql = completion_guard(complete.clone()).to_string(PostgresQueryBuilder);
            for expected in [
                r#""o"."applied""#,
                r#""o"."actor_id" = (SELECT auth.uid())"#,
                "private.deletion_operation",
                "private.deletion_permit",
                r#""p"."expires_at" > clock_timestamp()"#,
                r#""plan"."snapshot" -> 'blockers'"#,
                r#""plan"."snapshot" -> 'scope'"#,
                r#""o"."objects" = CAST('[]' AS jsonb)"#,
            ] {
                assert!(sql.contains(expected), "{expected} missing from {sql}");
            }
            let completion = completion().to_string(PostgresQueryBuilder);
            assert!(completion.contains(r#""status" IN ('pending', 'failed')"#));
            let plans = plans(Expr::val(true)).to_string(PostgresQueryBuilder);
            assert!(plans.contains(r#""o"."status" = 'completed'"#));
            assert!(plans.contains(r#""perm"."expires_at" > clock_timestamp()"#));
        }
    }
}
pub(super) fn install(out: &mut impl Write, worker: &str) -> io::Result<()> {
    if !fence::valid(worker) {
        return Err(io::Error::other("invalid cleanup executor"));
    }
    let complete = command(worker, "complete");
    let guard = views::completion_guard(complete.clone()).to_string(PostgresQueryBuilder);
    let completion = views::completion().to_string(PostgresQueryBuilder);
    let plans = views::plans(complete.clone()).to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"
-- Neither the physical operations table nor the general operation view
-- accepts a scope rewrite. Only an applied, reviewed transition can clear it.
revoke update(status,completed_at,objects,scope) on private.removal_operations from "{worker}";
create or replace view private.removal_completion_guard with(security_barrier=true) as {guard}
 with local check option;
create or replace view private.removal_completion with(security_barrier=true) as {completion};
create or replace view private.removal_plans with(security_barrier=true) as {plans};
revoke all on private.removal_completion_guard,private.removal_completion,private.removal_plans
 from public,anon,authenticated,service_role,"{worker}";
grant select,update(status,completed_at,objects,scope) on private.removal_completion to "{worker}";
grant select,delete on private.removal_plans to "{worker}";
"#
    )?;
    let apply = command(worker, "apply");
    for (table, name, event, native, function_hash, trigger_hash) in [
        (
            "public.jobs",
            "clean_deleted_job_notifications",
            "after delete",
            apply.clone().and(selected("id", "luminovia.cleanup_jobs")),
            "11441443dca45e3f14a0b4aa7947fb71ec437406ed79a42ef56b20cae43fe9a0",
            "2cb60134d2f1ee5988f25643c41c885bd8172f514a5aa5a1437348e3c8ff87b5",
        ),
        (
            "private.customer_order_receipts",
            "clean_customer_order_receipt",
            "after delete",
            apply.and(selected("notification_id", "luminovia.cleanup_receipts")),
            "5a4f9a00e26ce41ac5c9d06560c35586dd6b95493e566977a95e3b28dafd468e",
            "4e8861744adda73171a23166d641bee67b6cb6c954dc243fed568a43199d6c94",
        ),
        (
            "private.deletion_operations",
            "clear_completed_deletion_review",
            "before update of status",
            complete.and(completion_transition()),
            "e67d2f45386996c214cb6264024fea397c89a68b49d50f850d572a76c8b67acc",
            "6c1209cbc390cc9f7550df0eb4cba930005a3c91b1f7d7dafb749eda411c42d1",
        ),
    ] {
        let mut when = native.is_not(true);
        if table == "private.deletion_operations" {
            when = Expr::col(("new", "status"))
                .eq("completed")
                .and(Expr::col(("old", "status")).ne("completed"))
                .and(when);
        }
        let mut predicate = String::new();
        PostgresQueryBuilder.prepare_expr(&when, &mut predicate);
        let check = verification::check(worker, table, name, function_hash, trigger_hash);
        let comment = verification::comment(worker, table, name);
        // Never use missing transaction settings as permission to skip a hook.
        writeln!(
            out,
            r#"
lock table {table} in share row exclusive mode;
{check};
create or replace trigger {name} {event} on {table} for each row
 when ({predicate}) execute function private.{name}();
{comment}
\gexec
"#
        )?;
    }
    Ok(())
}

fn command(worker: &str, action: &str) -> Expr {
    let operation = setting("private.deletion_operation");
    let permit = setting("private.deletion_permit");
    let nonempty = |value| Expr::from(Func::cust("NULLIF").arg(value).arg(""));
    Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(worker.to_owned()).cast_as("name"))
        .and(
            Func::cust("pg_catalog.current_setting")
                .arg("role")
                .eq("none"),
        )
        .and(setting("request.path").eq("/rpc/deletion_execution"))
        .and(nonempty(operation.clone()).eq(setting("luminovia.removal_operation")))
        .and(nonempty(permit.clone()).is_not_null())
        .and(
            setting("luminovia.removal_cleanup").eq(Expr::val(format!("{action}:"))
                .concatenate(operation)
                .concatenate(":")
                .concatenate(permit)),
        )
}

fn selected(column: &'static str, setting_name: &'static str) -> Expr {
    Expr::col(("old", column)).cast_as("text").eq(PgFunc::any(
        Func::cust("pg_catalog.string_to_array")
            .arg(setting(setting_name))
            .arg(","),
    ))
}

fn completion_transition() -> Expr {
    let new = |name| Expr::col(("new", name));
    let empty = || Expr::val("[]").cast_as("jsonb");
    new("id")
        .cast_as("text")
        .eq(setting("private.deletion_operation"))
        .and(Expr::col(("old", "id")).equals(("new", "id")))
        .and(Expr::col(("old", "actor_id")).equals(("new", "actor_id")))
        .and(new("applied"))
        .and(new("scope").eq(empty()))
        .and(new("objects").eq(empty()))
        .and(new("completed_at").is_not_null())
}
