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
    body: &'static str,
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
        body: r#"begin if new.archived_at is null and new.completed_at is null and exists(select 1 from public.profiles where id=new.responsible_user_id and active) and coalesce((select reminders from private.notification_preferences where user_id=new.responsible_user_id),true) and (tg_op='INSERT' or new.responsible_user_id is distinct from old.responsible_user_id or new.due_at is distinct from old.due_at or new.title is distinct from old.title or old.archived_at is not null) then insert into public.notifications(user_id,kind,resource_id) values(new.responsible_user_id,'readiness_task',new.id) on conflict(user_id,kind,resource_id) do update set read_at=null,created_at=clock_timestamp(); end if; return new; end;"#,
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
        body: r#"begin if new.state is distinct from old.state and new.register_status is not distinct from old.register_status then new.register_status := case new.state when 'attended' then 'present' when 'absent' then 'absent' else null end; end if; return new; end;"#,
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
        body: r#"begin if coalesce(private.academy_course_access_status() = 'active', false) then new.academy_pdf_brand := private.academy_pdf_brand(); else new.academy_pdf_brand := null; end if; return new; end;"#,
        guard: r#"current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and current_setting('luminovia.ws_action',true)='completion_issue'
 and new.run_id::text=current_setting('luminovia.workspace_run',true) and new.user_id=auth.uid()
 and starts_with(current_query(),'with changed as (insert into private.ws_edit_cert(run_id,user_id,snapshot,academy_pdf_brand)')"#,
    },
];

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    const PROBE: &str = "luminovia_learning_transition_check";
    for Hook {
        table,
        event,
        name,
        routine,
        privilege,
        expected,
        body,
        guard,
    } in HOOKS
    {
        let condition = format!(
            "(session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0 and ({guard})) is not true"
        );
        writeln!(
            out,
            r#"create trigger {PROBE} {event} on {table} for each row
when ({condition}) execute function private.{routine}();
select (case when exists(select from pg_trigger t join pg_proc p on p.oid=t.tgfoid
 join pg_language l on l.oid=p.prolang join pg_trigger probe on probe.tgrelid=t.tgrelid and probe.tgname='{PROBE}'
 where t.tgrelid='{table}'::regclass and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{routine}()') and l.lanname='plpgsql'
 and p.prokind='f' and p.provolatile='v' and p.proparallel='u' and not p.proretset and not p.proisstrict
 and p.prorettype='trigger'::regtype and p.prosecdef={privilege} and p.proconfig=array['search_path=""']::text[]
 and btrim(regexp_replace(p.prosrc,'[[:space:]]+',' ','g'))=$body${body}$body$
 and (pg_get_triggerdef(t.oid)=$expected${expected}$expected$
 or pg_get_triggerdef(t.oid)=replace(pg_get_triggerdef(probe.oid),'CREATE TRIGGER {PROBE} ','CREATE TRIGGER {name} ')))
 then '{login}' else '' end)::regrole;
drop trigger {PROBE} on {table};
create or replace trigger {name} {event} on {table} for each row
when ({condition}) execute function private.{routine}();
comment on trigger {name} on {table} is 'Luminovia Rust learning transitions v1';"#
        )?;
    }
    Ok(())
}
