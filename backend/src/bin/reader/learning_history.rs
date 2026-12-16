//! Narrow revision heads for enrolment writes and guarded legacy hooks.
use super::Projection;
use std::io::{self, Write};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "learning_pin_scope",
        r#"with target as (
 select nullif(current_setting('luminovia.pin_run',true),'')::uuid run_id,
 nullif(current_setting('luminovia.pin_learner',true),'')::uuid learner_id,
 current_setting('luminovia.pin_status',true) status,
 current_setting('luminovia.pin_operation',true) operation,
 current_setting('request.path',true) route
 from private.reader_identity a where a.operational or a.participant
 )
 select t.run_id,t.learner_id,t.operation
 from target t where t.status in ('enrolled','completed') and t.operation in ('insert-v1','update-v1')
 and ((t.route='/rpc/manage_course_enrolment' and exists(
 select from private.enrol_target e where e.id=t.run_id and e.person=t.learner_id))
 or (t.route='/rpc/assign_company_participant_courses' and t.status='enrolled' and exists(
 select from private.participant_target a join public.course_runs r on r.id=t.run_id and r.organisation_id=a.org and r.archived_at is null
 where a.target=t.learner_id and r.id=any(nullif(current_setting('luminovia.participant_runs',true),'')::uuid[])))
 or (t.route in ('/rpc/enrol_learning_program','/rpc/start_learning_program_course')
 and t.operation='insert-v1' and t.status='enrolled'
 and exists(select from private.paths_activation a where a.run=t.run_id)
 and exists(select from private.paths_person p where p.id=t.learner_id)
 and exists(select from private.paths_actor where writable)))"#,
    ),
    Projection::new(
        "learning_pin_versions",
        r#"select v.content,v.completion_policy from private.learning_pin_scope t
left join lateral (
 select c.version content,null::integer completion_policy from private.course_content_revisions c where c.course_run_id=t.run_id
 union all
 select null::integer,p.version from private.course_completion_policies p where p.run_id=t.run_id and t.operation='insert-v1'
) v on true"#,
    ),
];

struct Hook {
    event: &'static str,
    name: &'static str,
    routine: &'static str,
    // Exact PostgreSQL 17 pg_get_functiondef fingerprint under pg_catalog.
    definition: &'static str,
    guard: &'static str,
}

const ROW: &str = r#"new.course_run_id::text=current_setting('luminovia.pin_run',true)
 and new.user_id::text=current_setting('luminovia.pin_learner',true)
 and new.status=current_setting('luminovia.pin_status',true) and new.status in ('enrolled','completed')
 and current_setting('request.path',true) in ('/rpc/manage_course_enrolment','/rpc/assign_company_participant_courses',
 '/rpc/enrol_learning_program','/rpc/start_learning_program_course')"#;

const HOOKS: &[Hook] = &[
    Hook {
        event: "BEFORE INSERT OR UPDATE OF status",
        name: "course_enrolment_pin_content_version",
        routine: "pin_course_content_version",
        definition: "e936f3669888b7afc429a80915786890e23670372ecb05459a6e275f7c872797",
        guard: r#"((current_setting('luminovia.pin_operation',true)='insert-v1' and (
 starts_with(current_query(),'with changed as (insert into private.enrol_write_registration(') or
 starts_with(current_query(),'insert into private.participant_assign_enrolments(') or
 starts_with(current_query(),'with changed as (insert into private.path_enrol_courses(')))
 or (current_setting('luminovia.pin_operation',true)='update-v1' and (
 starts_with(current_query(),'update private.enrol_write_registration set status=$1,course_content_version=$2,')
 or starts_with(current_query(),$insert$update private.participant_assign_enrolments set status='enrolled',course_content_version=$2,$insert$))))"#,
    },
    Hook {
        event: "BEFORE INSERT",
        name: "course_enrolment_pin_completion_policy",
        routine: "pin_course_completion_policy",
        definition: "0a127655daeee0e35b0de8c53e805f55824807f98058cd3301532826fdb387cf",
        guard: r#"current_setting('luminovia.pin_operation',true)='insert-v1' and (
 starts_with(current_query(),'with changed as (insert into private.enrol_write_registration(') or
 starts_with(current_query(),'insert into private.participant_assign_enrolments(') or
 starts_with(current_query(),'with changed as (insert into private.path_enrol_courses('))"#,
    },
];

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    HOOKS
        .iter()
        .map(|hook| {
            (
                "public.course_enrolments".to_owned(),
                hook.name.to_owned(),
                hook.routine.to_owned(),
                hook.definition.to_owned(),
            )
        })
        .collect()
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    const PROBE: &str = "luminovia_learning_pin_check";
    const TABLE: &str = "public.course_enrolments";
    for Hook {
        event,
        name,
        routine,
        definition,
        guard,
    } in HOOKS
    {
        let condition = format!(
            "(session_user='{login}'::name and current_user='authenticated'::name and pg_trigger_depth()=0 and ({ROW}) and ({guard})) is not true"
        );
        let original = &condition;
        let condition = super::writers::activity_guard(original);
        let prior = super::writers::prior_pin_guard(original);
        const PRIOR: &str = "luminovia_learning_pin_prior_check";
        const LEGACY: &str = "luminovia_learning_pin_legacy_check";
        writeln!(
            out,
            r#"create trigger {LEGACY} {event} on {TABLE} for each row
when ({original}) execute function private.{routine}();
create trigger {PRIOR} {event} on {TABLE} for each row
when ({prior}) execute function private.{routine}();
create trigger {PROBE} {event} on {TABLE} for each row
when ({condition}) execute function private.{routine}();
select (case when exists(select from pg_trigger t join pg_proc p on p.oid=t.tgfoid
 join pg_language l on l.oid=p.prolang join pg_trigger probe on probe.tgrelid=t.tgrelid and probe.tgname in ('{PROBE}','{LEGACY}','{PRIOR}')
 where t.tgrelid='{TABLE}'::regclass and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{routine}()') and l.lanname='plpgsql'
 and p.prokind='f' and p.provolatile='v' and p.proparallel='u' and not p.proretset and not p.proisstrict
 and p.prorettype='trigger'::regtype and p.prosecdef and p.proconfig=array['search_path=""']::text[]
 and encode(sha256(convert_to(pg_get_functiondef(p.oid),'UTF8')),'hex')='{definition}'
 and (pg_get_triggerdef(t.oid)=$expected$CREATE TRIGGER {name} {event} ON {TABLE} FOR EACH ROW EXECUTE FUNCTION private.{routine}()$expected$
 or pg_get_triggerdef(t.oid)=replace(pg_get_triggerdef(probe.oid),'CREATE TRIGGER '||probe.tgname||' ','CREATE TRIGGER {name} ')))
 then '{login}' else '' end)::regrole;
drop trigger {PRIOR} on {TABLE};
drop trigger {PROBE} on {TABLE};
drop trigger {LEGACY} on {TABLE};
create or replace trigger {name} {event} on {TABLE} for each row
when ({condition}) execute function private.{routine}();
comment on trigger {name} on {TABLE} is 'Luminovia Rust enrolment pins v1';"#
        )?;
    }
    Ok(())
}
