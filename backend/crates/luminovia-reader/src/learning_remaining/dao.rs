//! Pinned transition trigger definitions, prior guards, and DDL for learning_remaining.
use std::io::{self, Write};

pub(super) struct Hook {
    pub table: &'static str,
    pub event: &'static str,
    pub name: &'static str,
    pub routine: &'static str,
    pub privilege: bool,
    pub expected: &'static str,
    // Exact PostgreSQL 17 pg_get_functiondef fingerprint under pg_catalog.
    pub definition: &'static str,
    pub guard: &'static str,
}

// Historical trigger prefixes and PostgreSQL 17 normalized DDL verified on upgrade.
pub(super) const HOOKS: &[Hook] = &[
    Hook {
        table: "private.course_readiness_tasks",
        event: "AFTER INSERT OR UPDATE",
        name: "notify_readiness_task",
        routine: "notify_readiness_task",
        privilege: true,
        expected: r#"CREATE TRIGGER notify_readiness_task AFTER INSERT OR UPDATE ON private.course_readiness_tasks FOR EACH ROW EXECUTE FUNCTION private.notify_readiness_task()"#,
        definition: "cfab94a13482d021581c960b12b6febfef28768db41b46d31f3d0d8d3f5726ca",
        guard: r#"new.course_run_id::text=current_setting('luminovia.start_run',true) and (
 (current_setting('request.path',true)='/rpc/save_readiness_task' and (
 starts_with(current_query(),'with changed as (insert into private.start_edit_tasks(course_run_id,title,responsible_user_id,required,due_at)')
 or starts_with(current_query(),'with changed as (update private.start_edit_tasks set title=$1,responsible_user_id=$2::text::uuid,required=$3,due_at=$4::text::timestamptz,')))
 or (current_setting('request.path',true)='/rpc/complete_readiness_task'
 and new.archived_at is null
 and starts_with(current_query(),'with changed as (update private.start_done_tasks set completed_at=')))"#,
    },
    Hook {
        table: "private.course_attendance",
        event: "BEFORE UPDATE OF state, register_status",
        name: "sync_legacy_attendance_register",
        routine: "sync_legacy_attendance_register",
        privilege: false,
        expected: r#"CREATE TRIGGER sync_legacy_attendance_register BEFORE UPDATE OF state, register_status ON private.course_attendance FOR EACH ROW EXECUTE FUNCTION private.sync_legacy_attendance_register()"#,
        definition: "ad0442c31dc9501ccdbeb847b9ad06d97012f35cb948ddee1e771bda592fe4ef",
        guard: r#"((current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and current_setting('luminovia.ws_action',true)='attendance_verify'
 and new.session_id::text=current_setting('luminovia.ws_session',true)
 and new.user_id::text=current_setting('luminovia.ws_user',true)
 and starts_with(current_query(),'update private.ws_edit_attendance set state=$1,minutes=$2,register_status=$3,'))
 or (current_setting('request.path',true) in ('/rpc/save_course_session_attendance','/rpc/import_course_session_attendance')
 and new.session_id::text=current_setting('luminovia.att_session',true)
 and new.user_id::text=current_setting('luminovia.att_user',true)
 and starts_with(current_query(),'update private.att_write_mark set state=$1,minutes=$2,register_status=$3,')))"#,
    },
    Hook {
        table: "private.course_completion_records",
        event: "BEFORE INSERT",
        name: "academy_completion_pdf_brand",
        routine: "snapshot_academy_completion_pdf_brand",
        privilege: false,
        expected: r#"CREATE TRIGGER academy_completion_pdf_brand BEFORE INSERT ON private.course_completion_records FOR EACH ROW EXECUTE FUNCTION private.snapshot_academy_completion_pdf_brand()"#,
        definition: "d0717fb94d8c03acb0c922b44478c1a1b3812f6d0853d128b60dbb28a65d4113",
        guard: r#"current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and current_setting('luminovia.ws_action',true)='completion_issue'
 and new.run_id::text=current_setting('luminovia.workspace_run',true) and new.user_id=auth.uid()
 and starts_with(current_query(),'with changed as (insert into private.ws_edit_cert(run_id,user_id,snapshot,academy_pdf_brand)')"#,
    },
];

pub(super) const PRIOR: &str = "luminovia_learning_transition_prior";
pub(super) const PREVIOUS: &str = "luminovia_learning_transition_previous";
pub(super) const PROBE: &str = "luminovia_learning_transition_check";

// Pinned v1 wire prefix matched inside the trigger guard before DAO replacement.
pub(super) const MARK_PREFIX: &str = "starts_with(current_query(),'update private.att_write_mark set state=$1,minutes=$2,register_status=$3,')";

/// Format the legacy WHEN condition before upgrading with typed signatures.
pub(super) fn original_condition(login: &str, guard: &str) -> String {
    // Trigger WHEN predicates cannot be built with sea-query statements.
    format!(
        "(session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0 and ({guard})) is not true"
    )
}

/// Emit temporary probes, verification check, drop, and replacement trigger DDL.
pub(super) fn write_hook_ddl(
    out: &mut impl Write,
    hook: &Hook,
    original: &str,
    prior: &str,
    condition: &str,
    verification: &str,
) -> io::Result<()> {
    let Hook {
        table,
        event,
        name,
        routine,
        ..
    } = hook;
    // Trigger DDL and COMMENT statements cannot be expressed via sea-query.
    writeln!(
        out,
        r#"create trigger {PREVIOUS} {event} on {table} for each row
when ({original}) execute function private.{routine}();
create trigger {PRIOR} {event} on {table} for each row
when ({prior}) execute function private.{routine}();
create trigger {PROBE} {event} on {table} for each row
when ({condition}) execute function private.{routine}();
{verification};
drop trigger {PREVIOUS} on {table};
drop trigger {PRIOR} on {table};
drop trigger {PROBE} on {table};
create or replace trigger {name} {event} on {table} for each row
when ({condition}) execute function private.{routine}();
comment on trigger {name} on {table} is 'Luminovia Rust learning transitions v1';"#
    )
}
