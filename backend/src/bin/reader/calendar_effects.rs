//! Exact command guards cover only work performed in the signed calendar
//! handlers. Other writers retain both calendar conflict hooks.
use super::commands::Commands;
use luminovia_backend::calendar_effects_sql::*;
use std::io::{self, Write};
fn typed(old: &str) -> io::Result<String> {
    luminovia_backend::invoice_repository::calendar_signature(old)
        .ok_or_else(|| io::Error::other("missing calendar signature"))
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let profile = typed(PROFILE)?;
    let gate=format!("current_user='authenticated' and current_setting('request.method',true)='POST'
        and current_setting('request.path',true) in('/rpc/save_lecturer_availability','/rpc/remove_lecturer_availability','/rpc/apply_json_calendar_commands')
        and exists(select from private.personal_capabilities) and current_query() collate \"C\" in ($lock${PROFILE}$lock$,$lock${profile}$lock$)");
    // UPDATE(id) is required for FOR SHARE. The exact SELECT gate and local
    // check option keep the view from being usable as a profile write API.
    c.install(
        "calendar_",
        &gate,
        &[(
            "locked_profile",
            "id",
            "public.profiles",
            "id=auth.uid() and active",
            "select,update(id)",
        )],
    )?;
    c.install("calendar_","current_user='authenticated' and current_setting('request.method',true)='POST'
        and current_setting('request.path',true) in('/rpc/save_lecturer_availability','/rpc/apply_json_calendar_commands')
        and exists(select from private.personal_capabilities where staff)",&[
        ("confirmed","starts_at,ends_at","public.assignment_sessions a",
         "a.lecturer_id=auth.uid() and a.released_at is null and exists(select from public.job_claims c where c.id=a.claim_id and c.status='confirmed')","select")
    ])
}

struct Hook {
    table: &'static str,
    event: &'static str,
    level: &'static str,
    name: &'static str,
    routine: &'static str,
    digest: &'static str,
    guard: &'static str,
    statements: &'static [(&'static str, &'static str)],
}
const ZONE: &str = "validate_personal_event_time_zones";
const ZONE_HASH: &str = "811e5cb33b7b012778e8eba47e7f00189274f0bca184fcca22b65281bee96733";
const BATCH: &str = "/rpc/apply_json_calendar_commands";
const SAVE: &str = "/rpc/save_lecturer_availability";
const HOOKS: &[Hook] = &[
    Hook {
        table: "personal_events",
        event: "BEFORE INSERT OR UPDATE",
        level: "FOR EACH ROW",
        name: "personal_assignment_conflict",
        routine: "check_personal_event",
        digest: "95be4ddebc3ddd576c823d854281ff3a23828a22f56e53cd8f409baf91bfe31f",
        guard: "new.user_id=auth.uid()",
        statements: &[
            (BATCH, ADD),
            (BATCH, EDIT),
            ("/rpc/create_my_personal_event_series", SERIES),
            ("/rpc/import_my_calendar", IMPORT),
        ],
    },
    Hook {
        table: "lecturer_availability",
        event: "BEFORE INSERT OR UPDATE OF user_id, kind, starts_at, ends_at",
        level: "FOR EACH ROW",
        name: "availability_conflict_guard",
        routine: "check_availability_window",
        digest: "22cc288d17d117558b38b6f303699200e1a75cf8dd8f98ab05608d089f7f0580",
        guard: "new.user_id=auth.uid()",
        statements: &[
            (BATCH, AVAILABLE_CREATE),
            (BATCH, AVAILABLE_EDIT),
            (SAVE, AVAILABLE_CREATE),
            (SAVE, AVAILABLE_EDIT),
        ],
    },
    Hook {
        table: "personal_events",
        event: "BEFORE UPDATE",
        level: "FOR EACH ROW",
        name: "personal_event_edit_version",
        routine: "bump_personal_event_edit_version",
        digest: "dd503b181710da0899f2a262f05d8fc703fd404c91a7d0495bbabf2560c0073c",
        guard: "new.user_id=auth.uid() and old.user_id=new.user_id and new.id=old.id and new.edit_version::bigint=old.edit_version::bigint+1",
        statements: &[(BATCH, EDIT)],
    },
    Hook {
        table: "personal_events",
        event: "AFTER INSERT",
        level: "REFERENCING NEW TABLE AS new_events FOR EACH STATEMENT",
        name: "personal_time_zone_insert",
        routine: ZONE,
        digest: ZONE_HASH,
        guard: "true",
        statements: &[
            (BATCH, ADD),
            ("/rpc/create_my_personal_event_series", SERIES),
            ("/rpc/import_my_calendar", IMPORT),
        ],
    },
    Hook {
        table: "personal_events",
        event: "AFTER UPDATE",
        level: "REFERENCING OLD TABLE AS old_events NEW TABLE AS new_events FOR EACH STATEMENT",
        name: "personal_time_zone_update",
        routine: ZONE,
        digest: ZONE_HASH,
        guard: "true",
        statements: &[(BATCH, EDIT)],
    },
    Hook {
        table: "lecturer_availability",
        event: "BEFORE INSERT OR UPDATE OF time_zone",
        level: "FOR EACH ROW",
        name: "availability_valid_zone",
        routine: "validate_time_zone",
        digest: "2dbb0a35fc7c2bfd27d048f018090771388d5a4ba720194a82631677d4fb53cf",
        guard: "new.user_id=auth.uid()",
        statements: &[
            (BATCH, AVAILABLE_CREATE),
            (BATCH, AVAILABLE_EDIT),
            (SAVE, AVAILABLE_CREATE),
            (SAVE, AVAILABLE_EDIT),
        ],
    },
];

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
    const PREVIOUS: &str = "luminovia_calendar_effects_previous";
    const PROBE: &str = "luminovia_calendar_effects_check";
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
        let previous=statements.iter().map(|(path,sql)|format!("(current_setting('request.path',true)='{path}' and current_query() collate \"C\"=$cal${sql}$cal$)")).collect::<Vec<_>>().join(" or ");
        let commands=statements.iter().map(|(path,sql)|{
            let current=typed(sql)?;
            Ok(format!("(current_setting('request.path',true)='{path}' and current_query() collate \"C\" in ($cal${sql}$cal$,$cal${current}$cal$))"))
        }).collect::<io::Result<Vec<_>>>()?.join(" or ");
        let shape = format!("{event} ON public.{table} {level}");
        let call = format!("EXECUTE FUNCTION private.{routine}()");
        let definition = |commands: &str| {
            format!("{shape} WHEN ((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('request.method',true)='POST' and ({guard}) and ({commands})) is not true) {call}")
        };
        let old_body = definition(&previous);
        let body = definition(&commands);
        writeln!(
            out,
            r#"create trigger {PREVIOUS} {old_body};
create trigger {PROBE} {body};
select (case when exists(
 select from pg_trigger t join pg_trigger probe on probe.tgrelid=t.tgrelid and probe.tgname in ('{PROBE}','{PREVIOUS}')
 where t.tgrelid='public.{table}'::regclass and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{routine}()')
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{digest}'
 and (pg_get_triggerdef(t.oid)=$expected$CREATE TRIGGER {name} {shape} {call}$expected$
 or pg_get_triggerdef(t.oid)=replace(pg_get_triggerdef(probe.oid),'CREATE TRIGGER '||probe.tgname||' ','CREATE TRIGGER {name} ')))
 then '{login}' else '' end)::regrole;
drop trigger {PREVIOUS} on public.{table};
drop trigger {PROBE} on public.{table};
create or replace trigger {name} {body};
comment on trigger {name} on public.{table} is 'Luminovia Rust calendar commands v1';"#
        )?;
    }
    Ok(())
}

#[test]
fn old_and_current_calendar_commands_remain_scoped() {
    let mut out = Vec::new();
    install(&mut out, "calendar_writer").unwrap();
    let text = String::from_utf8(out).unwrap();
    for hook in HOOKS {
        for &(path, old) in hook.statements {
            let current = typed(old).unwrap();
            assert!(text.contains(&format!("current_setting('request.path',true)='{path}' and current_query() collate \"C\" in ($cal${old}$cal$,$cal${current}$cal$)")));
        }
    }
}
