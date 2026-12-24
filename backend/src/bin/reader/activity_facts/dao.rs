//! SeaQuery trigger probe checks and DDL templates for `activity_facts`.
use crate::trigger_catalogue::signature_hash;
use crate::trigger_verification::role_check;
use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query};
use std::io::{self, Write};

pub(super) const PROBE: &str = "luminovia_activity_state_check";
pub(super) const READINESS_PROBE: &str = "luminovia_activity_state_readiness_check";
pub(super) const PRIOR_PROBE: &str = "luminovia_activity_state_prior_check";

pub(super) struct HookDdl<'a> {
    pub login: &'a str,
    pub table: &'a str,
    pub event: &'a str,
    pub name: &'a str,
    pub routine: &'a str,
    pub digest: &'a str,
    pub handled: &'a str,
    pub readiness_before: Option<&'a str>,
    pub migrating_prior: Option<&'a str>,
}

/// Render the PostgreSQL `current_query()` allowlist predicate for trigger WHEN clauses.
pub(super) fn gate(statements: impl Iterator<Item = &'static str>) -> String {
    let sql = statements
        .map(|s| {
            assert!(!s.contains("$activity$"));
            format!("$activity${s}$activity$")
        })
        .collect::<Vec<_>>()
        .join(",\n");
    // Trigger WHEN predicates match exact `current_query()` text via dollar-quoted literals.
    format!(
        "current_user='authenticated'::name and pg_trigger_depth()=0 and current_query() collate \"C\" in ({sql})"
    )
}

fn probe_match(alias: &'static str, probe_name: &str, name: &str) -> Expr {
    let probe_def = Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col((alias, "oid")));
    let replaced = Func::cust("pg_catalog.replace")
        .arg(probe_def)
        .arg(format!("CREATE TRIGGER {probe_name} "))
        .arg(format!("CREATE TRIGGER {name} "));
    let sub = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_trigger"), alias)
        .and_where(Expr::col((alias, "tgrelid")).equals(("t", "tgrelid")))
        .and_where(Expr::col((alias, "tgname")).eq(probe_name))
        .and_where(
            Expr::from(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid"))))
                .eq(replaced),
        )
        .take();
    Expr::exists(sub)
}

fn verify_trigger(spec: &HookDdl<'_>) -> String {
    let HookDdl {
        login,
        table,
        event,
        name,
        routine,
        digest,
        readiness_before,
        migrating_prior,
        ..
    } = *spec;
    let relation = format!("private.{table}");
    let t_def = Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid")));
    let probe_def = Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("probe", "oid")));
    let replaced_probe = Func::cust("pg_catalog.replace")
        .arg(probe_def)
        .arg(format!("CREATE TRIGGER {PROBE} "))
        .arg(format!("CREATE TRIGGER {name} "));
    let original_ddl = format!(
        "CREATE TRIGGER {name} AFTER {event} ON {relation} FOR EACH ROW EXECUTE FUNCTION private.{routine}()"
    );
    let mut def_match = Expr::from(t_def.clone())
        .eq(original_ddl)
        .or(Expr::from(t_def).eq(replaced_probe));
    if readiness_before.is_some() {
        def_match = def_match.or(probe_match("old_ready", READINESS_PROBE, name));
    }
    if migrating_prior.is_some() {
        def_match = def_match.or(probe_match("prior", PRIOR_PROBE, name));
    }

    let fn_def = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
    let check = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_trigger"),
            "probe",
            Expr::col(("probe", "tgrelid"))
                .equals(("t", "tgrelid"))
                .and(Expr::col(("probe", "tgname")).eq(PROBE)),
        )
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val(relation).cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).eq(name))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(
            Expr::col(("t", "tgfoid"))
                .eq(Func::cust("pg_catalog.to_regprocedure").arg(format!("private.{routine}()"))),
        )
        .and_where(signature_hash(fn_def.into()).eq(digest))
        .and_where(def_match)
        .take();
    role_check(login, Expr::exists(check))
}

/// Emit temporary probe triggers, verification check, and replacement trigger DDL.
pub(super) fn write_hook_ddl(out: &mut impl Write, spec: &HookDdl<'_>) -> io::Result<()> {
    let HookDdl {
        login,
        table,
        event,
        name,
        routine,
        handled,
        readiness_before,
        migrating_prior,
        ..
    } = *spec;
    // Trigger DDL and COMMENT statements cannot be expressed via sea-query.
    if let Some(before) = readiness_before {
        writeln!(
            out,
            "create trigger {READINESS_PROBE} after {event} on private.{table} for each row when ((session_user='{login}'::name and {before}) is not true) execute function private.{routine}();"
        )?;
    }
    if let Some(prior) = migrating_prior {
        writeln!(
            out,
            "create trigger {PRIOR_PROBE} after {event} on private.{table} for each row when ((session_user='{login}'::name and {prior}) is not true) execute function private.{routine}();"
        )?;
    }
    let body = format!(
        "after {event} on private.{table} for each row when ((session_user='{login}'::name and {handled}) is not true) execute function private.{routine}()"
    );
    let verification = verify_trigger(spec);
    writeln!(
        out,
        r#"create trigger {PROBE} {body};
{verification};
drop trigger {PROBE} on private.{table};
create or replace trigger {name} {body};
comment on trigger {name} on private.{table} is 'Luminovia Rust scoped administration activity v1';"#
    )?;
    if readiness_before.is_some() {
        writeln!(out, "drop trigger {READINESS_PROBE} on private.{table};")?;
    }
    if migrating_prior.is_some() {
        writeln!(out, "drop trigger {PRIOR_PROBE} on private.{table};")?;
    }
    Ok(())
}
