//! Installed alongside the paired enrolment writers. The academy capacity
//! installer has already verified both login slots in this transaction.
use super::business_activity::sql;
use crate::participant_hooks::{Trigger, fingerprint, worker_fingerprint};
use std::io::{self, Write};

const DIGEST: &str = "2269a14116d884de3148b56e3d501d08a2a6f717eeb2e828350e5b2d6b093b4b";

pub(super) fn install(
    out: &mut impl Write,
    login: &str,
    command: bool,
    integration: &'static str,
) -> io::Result<()> {
    let removal = fingerprint(&[
        sql::REVIEWED_UPDATED_PARTICIPANT_CHANGE_MEMBERSHIP_2,
        luminovia_backend::invoice_repository::ScopedWrite::Remove.signature(),
        sql::UPDATED_ACADEMY_ROLE_PARTICIPANT_2,
        luminovia_backend::invoice_repository::academy_removal_signature(),
    ]);
    let [create, update, cancel] =
        *luminovia_backend::invoice_repository::registration_statements();
    let enrolment = fingerprint(&[
        create,
        update,
        cancel,
        sql::CREATED_ENROL_WRITE_REGISTRATION,
        sql::CREATED_PATH_ENROL_COURSES,
        luminovia_backend::invoice_repository::ScopedWrite::path_signature(),
        sql::REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS,
        luminovia_backend::invoice_repository::ScopedWrite::Assign.signature(),
        sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION,
        sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2,
        sql::REVIEWED_UPDATED_ACADEMY_ROLE_ENROLMENTS,
        luminovia_backend::invoice_repository::academy_enrolment_signature(),
        sql::REVIEWED_UPDATED_PARTICIPANT_CHANGE_ENROLMENTS,
        luminovia_backend::invoice_repository::ScopedWrite::Revoke.signature(),
        sql::REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS,
        luminovia_backend::invoice_repository::ScopedWrite::Restore.signature(),
    ]);
    let worker = worker_fingerprint(
        &[integration],
        &[luminovia_backend::invoice_repository::scoped_worker_dao::enrol_signature()],
    );
    let (prefix, role, writes) = if command {
        (
            "command",
            "authenticated",
            format!("({enrolment} or {removal})"),
        )
    } else {
        ("ciw", "service_role", worker.clone())
    };
    writeln!(
        out,
        r#"select (case when encode(sha256(convert_to(pg_get_functiondef(
 'private.active_company_participant(uuid,uuid)'::regprocedure),'UTF8')),'hex')='e265a1d4dd9c6e275313d28da01d3a88f36793e5734d547c6189ae7ebf31599f'
 then '{login}' else '' end)::regrole;
create or replace view private.{prefix}_participant_internal with(security_barrier=true) as
 select true enabled from private.installation_identity where singleton and edition='internal'
 and session_user='{login}'::name and current_user='{role}'::name and {writes};
create or replace view private.{prefix}_participant_courses with(security_barrier=true) as
 select c.id course_run_id,m.user_id,c.organisation_id from public.course_runs c
 join private.company_participant_memberships m on m.organisation_id=c.organisation_id and m.status='active'
 join public.profiles p on p.id=m.user_id and p.active
 where exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 and exists(select from private.{prefix}_participant_internal);
create or replace view private.{prefix}_participant_events with(security_barrier=true) as
 select organisation_id,kind,occurred_at from private.company_participant_activity
 where exists(select from private.{prefix}_participant_internal)
 and kind in('course_enrolment_changed','association_removed') with local check option;
revoke all on private.{prefix}_participant_courses,private.{prefix}_participant_internal,
 private.{prefix}_participant_events from public,anon,authenticated,service_role;
grant select on private.{prefix}_participant_courses,private.{prefix}_participant_internal to {role};
grant insert(organisation_id,kind,occurred_at) on private.{prefix}_participant_events to {role};"#
    )?;
    let base = Trigger {
        table: "public.course_enrolments",
        event: "AFTER INSERT OR UPDATE OF status",
        name: "capture_company_participant_enrolment_change",
        function: "capture_company_participant_activity",
        args: "",
        digest: DIGEST,
        original: "",
    };
    let paired = format!(
        "(session_user=:'cap_api'::name and current_user='authenticated'::name and {enrolment})
     or (session_user=:'cap_worker'::name and current_user='service_role'::name and {worker})"
    );
    base.paired(out, login, &paired)?;
    if command {
        Trigger {
            table: "private.company_participant_memberships",
            event: "AFTER UPDATE OF status",
            name: "capture_consented_company_participant_removal",
            original: "((old.status = 'active'::text) AND (new.status = 'removed'::text))",
            ..base
        }
        .install(
            out,
            login,
            &format!("current_user='authenticated'::name and {removal}"),
        )?;
    }
    Ok(())
}
