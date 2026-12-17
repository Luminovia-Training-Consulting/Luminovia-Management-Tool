//! Refuse unknown enrolment hooks before replacing a guard. PostgreSQL
//! canonicalizes trigger definitions, so compare against probes on the same table.
use crate::{trigger_catalogue::signature_hash, trigger_verification::role_check};
use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, extension::postgres::PgExpr};

fn definition(alias: &'static str) -> Expr {
    Func::cust("pg_catalog.pg_get_triggerdef")
        .arg(Expr::col((alias, "oid")))
        .into()
}
pub(super) fn enrolment(
    login: &str,
    table: &'static str,
    hook: &super::Hook,
    probes: [&'static str; 3],
) -> String {
    let name = hook.name;
    let routine = hook.routine;
    let original = format!(
        "CREATE TRIGGER {name} {} ON {table} FOR EACH ROW EXECUTE FUNCTION private.{routine}()",
        hook.event
    );
    let probe_name = Expr::val("CREATE TRIGGER ")
        .concatenate(Expr::col(("probe", "tgname")).cast_as("text"))
        .concatenate(" ");
    let normalized = Func::cust("pg_catalog.replace")
        .arg(definition("probe"))
        .arg(probe_name)
        .arg(format!("CREATE TRIGGER {name} "));
    let accepted = definition("t")
        .eq(original)
        .or(definition("t").eq(normalized));
    let source = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("p", "oid")));
    let expected = Func::cust("pg_catalog.to_regprocedure").arg(format!("private.{routine}()"));
    let config = Expr::val(r#"{"search_path=\"\""}"#).cast_as("text[]");
    let check = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_proc"),
            "p",
            Expr::col(("p", "oid")).equals(("t", "tgfoid")),
        )
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_language"),
            "l",
            Expr::col(("l", "oid")).equals(("p", "prolang")),
        )
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_trigger"),
            "probe",
            Expr::col(("probe", "tgrelid"))
                .equals(("t", "tgrelid"))
                .and(Expr::col(("probe", "tgname")).is_in(probes)),
        )
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val(table).cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).eq(name))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(Expr::col(("t", "tgfoid")).eq(expected))
        .and_where(Expr::col(("l", "lanname")).eq("plpgsql"))
        .and_where(Expr::col(("p", "prokind")).eq("f"))
        .and_where(Expr::col(("p", "provolatile")).eq("v"))
        .and_where(Expr::col(("p", "proparallel")).eq("u"))
        .and_where(Expr::col(("p", "proretset")).not())
        .and_where(Expr::col(("p", "proisstrict")).not())
        .and_where(Expr::col(("p", "prorettype")).eq(Expr::val("trigger").cast_as("regtype")))
        .and_where(Expr::col(("p", "prosecdef")))
        .and_where(Expr::col(("p", "proconfig")).eq(config))
        .and_where(signature_hash(source.into()).eq(hook.definition))
        .and_where(accepted)
        .take();
    role_check(login, Expr::exists(check))
}
