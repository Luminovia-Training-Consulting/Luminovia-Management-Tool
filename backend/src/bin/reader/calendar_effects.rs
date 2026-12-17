//! Exact command guards cover only work performed in the signed calendar
//! handlers. Other writers retain both calendar conflict hooks.
use super::commands::{Commands, path, setting, uid};
use crate::{
    trigger_catalogue::signature_hash,
    trigger_verification::{role_check, verified_probe},
};
use luminovia_backend::invoice_repository::CalendarCommand::{self, *};
use sea_query::{BinOper, Expr, ExprTrait, Func, Query};
use std::io::{self, Write};

// Historical text is only used to reproduce installed v1 trigger definitions.
// Match exhaustively so that a new operation cannot reuse another route's grant.
fn previous_wire(command: CalendarCommand) -> &'static str {
    match command {
        LockProfile => "select id from private.calendar_locked_profile for share",
        EditAvailability => "update private.personal_write_availability set kind=$2,starts_at=$3::text::timestamptz,ends_at=$4::text::timestamptz,time_zone=$5,
         notes=$6,share_with_management=$7,version=$8,updated_at=$9::text::timestamptz where id=$1::text::uuid and version=$10 /* calendar-v1 */",
        CreateAvailability => "insert into private.personal_write_availability(id,user_id,kind,starts_at,ends_at,time_zone,notes,share_with_management)
            values($1::text::uuid,auth.uid(),$2,$3::text::timestamptz,$4::text::timestamptz,$5,$6,$7) /* calendar-v1 */",
        EditEvent => "update private.planner_write_events set title=$1,description=$2,meeting_url=$3,starts_at=$4::text::timestamptz,
 ends_at=$5::text::timestamptz,time_zone=$6,edit_version=$7 where id=$8::text::uuid and edit_version=$9 returning id::text,edit_version /* calendar-v1 */",
        CreateEvent => "insert into private.planner_write_events(user_id,title,description,meeting_url,starts_at,ends_at,time_zone)
 values(auth.uid(),$1,$2,$3,$4::text::timestamptz,$5::text::timestamptz,$6) returning id::text,edit_version /* calendar-v1 */",
        CreateSeries => "insert into private.planner_write_events(user_id,title,description,meeting_url,time_zone,starts_at,ends_at,recurrence_series_id)
 select auth.uid(),$1,$2,$3,$4,e.a::timestamptz,e.b::timestamptz,$5::text::uuid from unnest($6::text[],$7::text[]) as e(a,b) /* calendar-v1 */",
        ImportEvents => "insert into private.planner_write_events(user_id,title,description,starts_at,ends_at,time_zone,import_key)
 select auth.uid(),e.title,e.description,e.a::timestamptz,e.b::timestamptz,e.zone,e.uid
 from unnest($1::text[],$2::text[],$3::text[],$4::text[],$5::text[],$6::text[]) as e(title,description,a,b,zone,uid)
 on conflict do nothing /* calendar-v1 */",
    }
}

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

struct Hook {
    table: &'static str,
    event: &'static str,
    level: &'static str,
    name: &'static str,
    routine: &'static str,
    digest: &'static str,
    guard: &'static str,
    statements: &'static [(&'static str, CalendarCommand)],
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
            (BATCH, CreateEvent),
            (BATCH, EditEvent),
            ("/rpc/create_my_personal_event_series", CreateSeries),
            ("/rpc/import_my_calendar", ImportEvents),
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
            (BATCH, CreateAvailability),
            (BATCH, EditAvailability),
            (SAVE, CreateAvailability),
            (SAVE, EditAvailability),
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
        statements: &[(BATCH, EditEvent)],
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
            (BATCH, CreateEvent),
            ("/rpc/create_my_personal_event_series", CreateSeries),
            ("/rpc/import_my_calendar", ImportEvents),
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
        statements: &[(BATCH, EditEvent)],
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
            (BATCH, CreateAvailability),
            (BATCH, EditAvailability),
            (SAVE, CreateAvailability),
            (SAVE, EditAvailability),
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
        let mut previous = Vec::with_capacity(statements.len());
        let mut commands = Vec::with_capacity(statements.len());
        for &(path, op) in *statements {
            let old = previous_wire(op);
            let current = op.signature();
            let condition = format!(
                "current_setting('request.path',true)='{path}' and current_query() collate \"C\""
            );
            previous.push(format!("({condition}=$cal${old}$cal$)"));
            commands.push(format!(
                "({condition} in ($cal${old}$cal$,$cal${current}$cal$))"
            ));
        }
        let shape = format!("{event} ON public.{table} {level}");
        let call = format!("EXECUTE FUNCTION private.{routine}()");
        let definition = |commands: &str| {
            format!("{shape} WHEN ((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('request.method',true)='POST' and ({guard}) and ({commands})) is not true) {call}")
        };
        let old_body = definition(&previous.join(" or "));
        let body = definition(&commands.join(" or "));
        let source = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
        let mut probe = verified_probe(
            &format!("public.{table}"),
            name,
            routine,
            &format!("CREATE TRIGGER {name} {shape} {call}"),
            [PROBE, PREVIOUS],
        );
        probe.and_where(signature_hash(source.into()).eq(*digest));
        let verification = role_check(login, Expr::exists(probe));
        writeln!(
            out,
            r#"create trigger {PREVIOUS} {old_body};
create trigger {PROBE} {body};
{verification};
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
        assert_eq!(format!("{:x}", digest.finalize()), expected, "{command:?}");
    }
}
