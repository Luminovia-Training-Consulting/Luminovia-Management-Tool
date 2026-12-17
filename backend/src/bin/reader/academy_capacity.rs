//! Two independently provisioned logins share a single enrolment trigger.
//! Keep the other installer’s login in the verified trigger comment. Empty
//! login slots never match a PostgreSQL session.
use super::business_activity::sql;
use luminovia_backend::invoice_repository::activity_fingerprint;
use std::io::{self, Write};

const FUNCTION_SHA: &str = "6469ba6184d9782dced9a30ee3513a684d1352a050269701da10d5cb2a551227";

const LEGACY_INTEGRATION_ENROL_SHA: &str =
    "0068c47cc10d3ad985272a8dc0f196f590a1649c6cde4caa94124d1937230ff2";

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    vec![(
        "public.course_enrolments".into(),
        "academy_course_capacity".into(),
        "guard_academy_course_capacity".into(),
        FUNCTION_SHA.into(),
    )]
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    // The pin projection is scoped to the actor, route, run and learner.
    facts(
        out,
        login,
        "command",
        "authenticated",
        "select run_id,learner_id from private.learning_pin_scope",
    )?;
    trigger(out, login, true)
}

pub(crate) fn install_worker(out: &mut impl Write, login: &str) -> io::Result<()> {
    facts(
        out,
        login,
        "ciw",
        "service_role",
        "select course run_id,user_id learner_id from private.ciw_target",
    )?;
    trigger(out, login, false)
}

fn facts(
    out: &mut impl Write,
    login: &str,
    prefix: &str,
    role: &str,
    scope: &str,
) -> io::Result<()> {
    writeln!(
        out,
        r#"create or replace view private.{prefix}_course_capacity with(security_barrier=true) as
 select s.run_id,s.learner_id,i.edition::text edition,r.published,
        d.run_id is not null draft,d.learner_capacity
 from ({scope}) s join public.course_runs r on r.id=s.run_id
 left join private.academy_course_draft_requests d on d.run_id=s.run_id
 cross join private.installation_identity i
 where session_user='{login}'::name and current_user='{role}'::name and i.singleton;
create or replace view private.{prefix}_course_others with(security_barrier=true) as
 select true occupied from private.{prefix}_course_capacity c
 join public.course_enrolments e on e.course_run_id=c.run_id and e.user_id<>c.learner_id
 where e.status in ('enrolled','completed');
revoke all on private.{prefix}_course_capacity,private.{prefix}_course_others from public,anon,authenticated,service_role;
grant select on private.{prefix}_course_capacity,private.{prefix}_course_others to {role};"#
    )
}

fn digest(statement: &str) -> String {
    activity_fingerprint(statement)
}

fn trigger(out: &mut impl Write, login: &str, command: bool) -> io::Result<()> {
    let event = "BEFORE INSERT OR UPDATE OF status, course_run_id, user_id";
    let name = "academy_course_capacity";
    let table = "public.course_enrolments";
    let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
    let call = "EXECUTE FUNCTION private.guard_academy_course_capacity()";
    let function = FUNCTION_SHA;
    let [
        create_registration,
        update_registration,
        cancel_registration,
    ] = luminovia_backend::invoice_repository::registration_statements().map(digest);
    let manage = digest(sql::CREATED_ENROL_WRITE_REGISTRATION);
    let update = digest(sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION);
    use luminovia_backend::invoice_repository::ScopedWrite;
    let typed_assign = digest(ScopedWrite::Assign.signature());
    let typed_restore = digest(ScopedWrite::Restore.signature());
    let typed_remove = digest(ScopedWrite::Revoke.signature());
    let assign = digest(sql::REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS);
    let restore = digest(sql::REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS);
    let enrol = digest(sql::CREATED_PATH_ENROL_COURSES);
    let typed_path = digest(luminovia_backend::invoice_repository::ScopedWrite::path_signature());
    let cancel = digest(sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2);
    let remove = digest(sql::REVIEWED_UPDATED_PARTICIPANT_CHANGE_ENROLMENTS);
    let revoke = digest(sql::REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS);
    let typed_revoke = digest(luminovia_backend::invoice_repository::academy_enrolment_signature());
    let integration = LEGACY_INTEGRATION_ENROL_SHA;
    let typed_integration =
        digest(luminovia_backend::invoice_repository::scoped_worker_dao::enrol_signature());
    let hash = "encode(sha256(convert_to(current_query(),'UTF8')),'hex')";
    let route = "current_setting('request.path',true)";
    let seal = "encode(sha256(convert_to(roles||':'||ddl,'UTF8')),'hex')";
    let marker = "Luminovia Rust academy capacity v1";
    let (slot, other) = if command {
        ("cap_api", "cap_worker")
    } else {
        ("cap_worker", "cap_api")
    };
    writeln!(
        out,
        r#"lock table {table} in share row exclusive mode;
with previous as (
 select pg_get_triggerdef(t.oid) ddl,obj_description(t.oid,'pg_trigger') marker
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.guard_academy_course_capacity()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{function}'
), known as (
 select *,split_part(marker,':',2)||':'||split_part(marker,':',3) roles from previous
), checked as (
 select case when ddl=$original${shape} {call}$original$ then ''
 else split_part(marker,':',{other_index}) end other_login
 from known where ddl=$original${shape} {call}$original$ or (
 starts_with(ddl,$start${shape} WHEN $start$)
 and roles ~ '^[a-z0-9_]*:[a-z0-9_]*$' and marker='{marker}:'||roles||':'||{seal})
)
select '{login}' {slot},(select other_login from checked) {other},
 (case when exists(select from checked) then '{login}' else '' end)::regrole cap_verified
 \gset
create or replace trigger {name} {event} on {table} for each row
 when ((pg_trigger_depth()=0 and (
  (session_user=:'cap_api'::name and current_user='authenticated'::name and new.status='removed' and (
    ({route}='/rpc/manage_course_enrolment' and {hash} in ('{manage}','{update}','{create_registration}','{update_registration}'))
    or ({route}='/rpc/cancel_own_course_enrolment' and {hash} in ('{cancel}','{cancel_registration}'))
    or ({route}='/rpc/remove_company_participant' and {hash} in ('{remove}','{typed_remove}'))
    or ({route}='/rpc/academy_set_member_role' and {hash} in ('{revoke}','{typed_revoke}'))))
  or (new.status in ('enrolled','completed')
   and current_setting('luminovia.capacity_checked',true)='v1/'||new.course_run_id::text||'/'||new.user_id::text||'/'||new.status::text
   and ((session_user=:'cap_api'::name and current_user='authenticated'::name and (
     ({route}='/rpc/manage_course_enrolment' and {hash} in ('{manage}','{update}','{create_registration}','{update_registration}'))
     or ({route}='/rpc/assign_company_participant_courses' and {hash} in ('{assign}','{restore}','{typed_assign}','{typed_restore}'))
     or ({route} in ('/rpc/enrol_learning_program','/rpc/start_learning_program_course') and {hash} in ('{enrol}','{typed_path}'))))
    or (session_user=:'cap_worker'::name and current_user='service_role'::name
     and current_setting('luminovia.ciw_purpose',true)='course-enrolment' and {hash} in ('{integration}','{typed_integration}'))))
 )) is not true)
 {call};
select format('comment on trigger {name} on {table} is %L','{marker}:'||roles||':'||{seal})
 from (select pg_get_triggerdef(t.oid) ddl,:'cap_api'||':'||:'cap_worker' roles
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}') installed
 \gexec"#,
        other_index = if command { 3 } else { 2 }
    )?;
    super::participant_activity::install(out, login, command, integration)
}
