//! Transition predicates scoped to the dedicated writer's exact mutations.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "learning_completion_brand_facts",
        r#"select b.name override_name,b.short_name override_short_name,b.theme_color override_theme_color,
 r.name release_name,r.short_name release_short_name,r.theme_color release_theme_color
 from private.ws_writer a cross join private.installation_identity i
 join private.installation_verified_licence l on l.installation_id=i.installation_id
 join private.academy_course_access s on s.installation_id=i.installation_id and s.release_commit=l.terms->>'release_commit'
 cross join private.academy_public_branding b
 left join private.academy_pdf_release_brand r on r.installation_id=i.installation_id and r.release_commit=s.release_commit
 where current_setting('request.path',true)='/rpc/academy_learning_action'
 and a.operation='completion_issue' and a.learner and a.writable and a.premium and a.actor=auth.uid()
 and i.singleton and i.edition<>'internal' and b.singleton and l.starts_at<=statement_timestamp() and statement_timestamp()<l.expires_at"#,
    ),
    Projection::new(
        "learning_readiness_recipient",
        r#"select t.id,t.responsible_user_id user_id from private.start_actor a
 join private.start_allowed c on c.id=a.target
 join private.course_readiness_tasks t on t.course_run_id=c.id
 join public.profiles p on p.id=t.responsible_user_id and p.active
 left join private.notification_preferences pref on pref.user_id=p.id
 where current_setting('request.path',true)='/rpc/save_readiness_task' and a.manager and a.internal
 and t.id=nullif(current_setting('luminovia.readiness_notice_task',true),'')::uuid
 and t.archived_at is null and t.completed_at is null and coalesce(pref.reminders,true)"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install("learning_","current_setting('request.path',true)='/rpc/save_readiness_task'",&[
        ("readiness_notice","user_id,kind,resource_id,created_at,read_at","public.notifications",
        "kind='readiness_task' and (user_id,resource_id) in(select user_id,id from private.learning_readiness_recipient)",
        "select,insert(user_id,kind,resource_id),update(created_at,read_at)"),
    ])
}

struct Hook {
    table: &'static str,
    event: &'static str,
    name: &'static str,
    routine: &'static str,
    privilege: bool,
    expected: &'static str,
    // Exact PostgreSQL 17 pg_get_functiondef fingerprint under pg_catalog.
    definition: &'static str,
    guard: &'static str,
}

const HOOKS: &[Hook] = &[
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

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    const PRIOR: &str = "luminovia_learning_transition_prior";
    const PREVIOUS: &str = "luminovia_learning_transition_previous";
    const PROBE: &str = "luminovia_learning_transition_check";
    for Hook {
        table,
        event,
        name,
        routine,
        privilege,
        expected,
        definition,
        guard,
    } in HOOKS
    {
        let original = format!(
            "(session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0 and ({guard})) is not true"
        );
        let prior = super::writers::activity_guard(&original);
        let mark = "starts_with(current_query(),'update private.att_write_mark set state=$1,minutes=$2,register_status=$3,')";
        let signed = super::participant_hooks::fingerprint(&[luminovia_backend::invoice_repository::mark_signature()]);
        let condition = prior.replace(mark, &format!("({mark} or {signed})"));
        writeln!(
            out,
            r#"create trigger {PREVIOUS} {event} on {table} for each row
when ({original}) execute function private.{routine}();
create trigger {PRIOR} {event} on {table} for each row
when ({prior}) execute function private.{routine}();
create trigger {PROBE} {event} on {table} for each row
when ({condition}) execute function private.{routine}();
select (case when exists(select from pg_trigger t join pg_proc p on p.oid=t.tgfoid
 join pg_language l on l.oid=p.prolang join pg_trigger probe on probe.tgrelid=t.tgrelid and probe.tgname in ('{PROBE}','{PREVIOUS}','{PRIOR}')
 where t.tgrelid='{table}'::regclass and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{routine}()') and l.lanname='plpgsql'
 and p.prokind='f' and p.provolatile='v' and p.proparallel='u' and not p.proretset and not p.proisstrict
 and p.prorettype='trigger'::regtype and p.prosecdef={privilege} and p.proconfig=array['search_path=""']::text[]
 and encode(sha256(convert_to(pg_get_functiondef(p.oid),'UTF8')),'hex')='{definition}'
 and (pg_get_triggerdef(t.oid)=$expected${expected}$expected$
 or pg_get_triggerdef(t.oid)=replace(pg_get_triggerdef(probe.oid),'CREATE TRIGGER '||probe.tgname||' ','CREATE TRIGGER {name} ')))
 then '{login}' else '' end)::regrole;
drop trigger {PREVIOUS} on {table};
drop trigger {PRIOR} on {table};
drop trigger {PROBE} on {table};
create or replace trigger {name} {event} on {table} for each row
when ({condition}) execute function private.{routine}();
comment on trigger {name} on {table} is 'Luminovia Rust learning transitions v1';"#
        )?;
    }
    Ok(())
}

pub(crate) fn trigger_pins() -> impl Iterator<Item = (String, String, String, String)> {
    HOOKS.iter().map(|h| {
        (
            h.table.to_owned(),
            h.name.to_owned(),
            h.routine.to_owned(),
            h.definition.to_owned(),
        )
    })
}

#[test]
fn transition_upgrade_preserves_prior_guards_and_scopes_typed_writers() {
    use luminovia_backend::invoice_repository::{attendance_signatures, certificate_activity_hooks};
    use sha2::{Digest, Sha256};
    let mut buffer = Vec::new();
    install(&mut buffer, "learning_writer").unwrap();
    let script = String::from_utf8(buffer).unwrap();
    let (_, verify) = attendance_signatures();
    let certificate = certificate_activity_hooks()[0].3[0];
    for (routine, query) in [
        ("sync_legacy_attendance_register", verify),
        ("snapshot_academy_completion_pdf_brand", certificate),
    ] {
        let hook = HOOKS.iter().find(|h| h.routine == routine).unwrap();
        let upgraded = super::writers::activity_guard(hook.guard);
        let fingerprint = format!("'{:x}'", Sha256::digest(query.as_bytes()));
        assert!(upgraded.contains(&fingerprint));
        assert!(script.contains(hook.guard));
        assert!(script.contains(&upgraded));
        for other in HOOKS.iter().filter(|h| h.routine != routine) {
            assert!(!super::writers::activity_guard(other.guard).contains(&fingerprint));
        }
    }
}
