//! Pinned v1 wire text and trigger DDL templates for calendar effects.
use luminovia_backend::invoice_repository::CalendarCommand::{self, *};
use std::io::{self, Write};

pub(super) struct Hook {
    pub table: &'static str,
    pub event: &'static str,
    pub level: &'static str,
    pub name: &'static str,
    pub routine: &'static str,
    pub digest: &'static str,
    pub guard: &'static str,
    pub statements: &'static [(&'static str, CalendarCommand)],
}

pub(super) const ZONE: &str = "validate_personal_event_time_zones";
pub(super) const ZONE_HASH: &str =
    "811e5cb33b7b012778e8eba47e7f00189274f0bca184fcca22b65281bee96733";
pub(super) const BATCH: &str = "/rpc/apply_json_calendar_commands";
pub(super) const SAVE: &str = "/rpc/save_lecturer_availability";
pub(super) const PREVIOUS: &str = "luminovia_calendar_effects_previous";
pub(super) const PROBE: &str = "luminovia_calendar_effects_check";

// Historical v1 wire text pinned byte-for-byte by SHA-256 tests and trigger probes.
pub(super) fn previous_wire(command: CalendarCommand) -> &'static str {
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

// Static trigger guard descriptors verified against pg_get_triggerdef.
pub(super) const HOOKS: &[Hook] = &[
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

/// Format the PostgreSQL trigger WHEN clause matching `request.path` and `current_query()`.
pub(super) fn command_condition(path: &str, old: &str, current: &str) -> (String, String) {
    // Trigger WHEN predicates compare raw `current_query()` via dollar-quoted literals.
    let condition =
        format!("current_setting('request.path',true)='{path}' and current_query() collate \"C\"");
    (
        format!("({condition}=$cal${old}$cal$)"),
        format!("({condition} in ($cal${old}$cal$,$cal${current}$cal$))"),
    )
}

/// Format a calendar trigger definition body for probes and installation.
pub(super) fn trigger_definition(
    shape: &str,
    call: &str,
    login: &str,
    guard: &str,
    commands: &str,
) -> String {
    // Trigger WHEN predicates cannot be built with sea-query statements.
    format!(
        "{shape} WHEN ((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('request.method',true)='POST' and ({guard}) and ({commands})) is not true) {call}"
    )
}

/// Format the unguarded PostgreSQL trigger DDL string for probe verification.
pub(super) fn original_trigger_ddl(name: &str, shape: &str, call: &str) -> String {
    // Static trigger DDL string compared against `pg_get_triggerdef`.
    format!("CREATE TRIGGER {name} {shape} {call}")
}

/// Write trigger probe, verification, drop, and replacement DDL.
pub(super) fn write_hook_ddl(
    out: &mut impl Write,
    table: &str,
    name: &str,
    old_body: &str,
    body: &str,
    verification: &str,
) -> io::Result<()> {
    // Trigger DDL and COMMENT statements cannot be expressed via sea-query.
    writeln!(
        out,
        r#"create trigger {PREVIOUS} {old_body};
create trigger {PROBE} {body};
{verification};
drop trigger {PREVIOUS} on public.{table};
drop trigger {PROBE} on public.{table};
create or replace trigger {name} {body};
comment on trigger {name} on public.{table} is 'Luminovia Rust calendar commands v1';"#
    )
}
