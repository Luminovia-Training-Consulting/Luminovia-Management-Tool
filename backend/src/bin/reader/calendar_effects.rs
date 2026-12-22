//! Exact command guards cover only work performed in the signed calendar
//! handlers. Other writers retain both calendar conflict hooks.
#[path = "calendar_effects_dao.rs"]
mod dao;
use super::commands::{Commands, path, setting, uid};
use crate::{
    trigger_catalogue::signature_hash,
    trigger_verification::{role_check, verified_probe},
};
use dao::{
    BATCH, HOOKS, Hook, PREVIOUS, PROBE, SAVE, command_condition, original_trigger_ddl,
    previous_wire, trigger_definition, write_hook_ddl,
};
use luminovia_backend::invoice_repository::CalendarCommand::LockProfile;
use sea_query::{BinOper, Expr, ExprTrait, Func, Query};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let request = Expr::custom_keyword("CURRENT_USER")
        .eq("authenticated")
        .and(setting("request.method").eq("POST"));
    let mut capabilities = Query::select()
        .expr(1)
        .from(("private", "personal_capabilities"))
        .take();
    let command = Expr::from(Func::cust("pg_catalog.current_query"))
        .binary(BinOper::Custom("COLLATE"), Expr::col("C"));
    let gate = request
        .clone()
        .and(path().is_in([SAVE, "/rpc/remove_lecturer_availability", BATCH]))
        .and(Expr::exists(capabilities.clone()))
        .and(command.is_in([previous_wire(LockProfile), LockProfile.signature()]));
    // FOR SHARE requires UPDATE(id). Only the two exact lock commands may see a row.
    c.install_built(
        "calendar_",
        gate,
        &[(
            "locked_profile",
            "id",
            "public.profiles",
            Expr::col("id").eq(uid()).and(Expr::col("active")),
            "select,update(id)",
        )],
    )?;
    capabilities.and_where(Expr::col("staff"));
    let claim = Query::select()
        .expr(1)
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "id")).equals(("a", "claim_id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    c.install_built(
        "calendar_",
        request
            .and(path().is_in([SAVE, BATCH]))
            .and(Expr::exists(capabilities)),
        &[(
            "confirmed",
            "starts_at,ends_at",
            "public.assignment_sessions a",
            Expr::col(("a", "lecturer_id"))
                .eq(uid())
                .and(Expr::col(("a", "released_at")).is_null())
                .and(Expr::exists(claim)),
            "select",
        )],
    )
}

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    HOOKS
        .iter()
        .map(|hook| {
            (
                format!("public.{}", hook.table),
                hook.name.to_owned(),
                hook.routine.to_owned(),
                hook.digest.to_ascii_lowercase(),
            )
        })
        .collect()
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for Hook {
        table,
        event,
        level,
        name,
        routine,
        digest,
        guard,
        statements,
    } in HOOKS
    {
        let mut previous = Vec::with_capacity(statements.len());
        let mut commands = Vec::with_capacity(statements.len());
        for &(path, op) in *statements {
            let (prev, curr) = command_condition(path, previous_wire(op), op.signature());
            previous.push(prev);
            commands.push(curr);
        }
        let shape = format!("{event} ON public.{table} {level}");
        let call = format!("EXECUTE FUNCTION private.{routine}()");
        let old_body = trigger_definition(&shape, &call, login, guard, &previous.join(" or "));
        let body = trigger_definition(&shape, &call, login, guard, &commands.join(" or "));
        let source = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
        let mut probe = verified_probe(
            &format!("public.{table}"),
            name,
            routine,
            &original_trigger_ddl(name, &shape, &call),
            [PROBE, PREVIOUS],
        );
        probe.and_where(signature_hash(source.into()).eq(*digest));
        let verification = role_check(login, Expr::exists(probe));
        write_hook_ddl(out, table, name, &old_body, &body, &verification)?;
    }
    Ok(())
}

#[test]
fn old_and_current_calendar_commands_remain_scoped() {
    let mut out = Vec::new();
    install(&mut out, "calendar_writer").unwrap();
    let text = String::from_utf8(out).unwrap();
    for hook in HOOKS {
        for &(path, command) in hook.statements {
            let old = previous_wire(command);
            let current = command.signature();
            assert!(text.contains(&format!("current_setting('request.path',true)='{path}' and current_query() collate \"C\" in ($cal${old}$cal$,$cal${current}$cal$)")));
        }
    }
}

// Snapshot exact v1/DAO pairs independently of the hook table. Reordering
// two operations must not silently authorize another command on a route.
#[test]
fn calendar_wire_pairs_match_f72e0e8() {
    use luminovia_backend::invoice_repository::CalendarCommand::*;
    use sha2::{Digest, Sha256};
    for (command, expected) in [
        (
            LockProfile,
            "98b39b513e168cb8defe294fef6b8c836149c4bcde858624b962128371fb8955",
        ),
        (
            EditAvailability,
            "e7b3c4ccd3bfe9d82f5ee84ca0954a8e314d38582b8095a3607108a0faf6d56d",
        ),
        (
            CreateAvailability,
            "c6550a16907eb3edda59d560226c007b765ee4f9d300acc9e8e7524e53a46c95",
        ),
        (
            EditEvent,
            "6984cfd8f63177e5abfcdc01ae73ffabffe8ed700972d3b44d6226527d7fa712",
        ),
        (
            CreateEvent,
            "65015b669848cbeabd10f67380c664038890d748833e923dffe0cf21667e45fe",
        ),
        (
            CreateSeries,
            "d15f5c236955c1a66832837c12138ccf3950d4d8351925a2a526693af16efcd3",
        ),
        (
            ImportEvents,
            "359e056980c00fe039462e3fd92027f10724f8538675a0af7129eb714f062e03",
        ),
    ] {
        let mut digest = Sha256::new();
        digest.update(previous_wire(command));
        digest.update([0]);
        digest.update(command.signature());
        assert_eq!(
            luminovia_backend::hex::encode_lower(&digest.finalize()),
            expected,
            "{command:?}"
        );
    }
}
