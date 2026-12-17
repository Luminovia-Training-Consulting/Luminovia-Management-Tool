//! Installer-only permissions for the caller-bound deletion worker.
//! Keep the original trigger handlers for every non-native writer.
use luminovia_backend::invoice_repository::removal::fence;
use std::io::{self, Write};

use crate::commands::setting;
use sea_query::extension::postgres::{PgExpr, PgFunc};
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, QueryBuilder};

#[path = "removal_cleanup/verification.rs"]
mod verification;
#[path = "removal_cleanup/views.rs"]
mod views;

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
