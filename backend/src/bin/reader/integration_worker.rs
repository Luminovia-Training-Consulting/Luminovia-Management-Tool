//! Offline provisioning for a dedicated NOINHERIT company integration worker login.
//! Never provision the reader login or PostgREST authenticator here.
use std::io::{self, Write};

fn view(out: &mut impl Write, name: &str, rows: &str, rights: &str) -> io::Result<()> {
    let check = if rights.contains("insert") || rights.contains("update") {
        " with cascaded check option"
    } else {
        ""
    };
    writeln!(
        out,
        "create or replace view private.ciw_{name} with (security_barrier=true) as {rows}{check};
 revoke all on private.ciw_{name} from public,anon,authenticated,service_role;
 grant {rights} on private.ciw_{name} to service_role;"
    )
}
pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    if login.len() > 63
        || !login.starts_with(|c: char| c.is_ascii_lowercase())
        || !login
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        || matches!(
            login,
            "postgres"
                | "supabase_admin"
                | "anon"
                | "authenticated"
                | "authenticator"
                | "service_role"
        )
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid company integration worker login",
        ));
    }
    view(out,"identity",&format!("select installation_id,edition from private.installation_identity i where i.singleton
 and session_user='{login}'::name and current_user='service_role' and current_setting('role',true)='service_role'
 and i.installation_id=nullif(current_setting('luminovia.ciw_installation',true),'')::uuid
 and (i.edition='internal' or exists(select from private.installation_verified_licence l join private.academy_course_access a using(installation_id)
 where l.installation_id=i.installation_id and l.starts_at<=statement_timestamp() and statement_timestamp()<l.expires_at
 and l.terms->>'release_commit'=a.release_commit))"),"select,update(installation_id)")?;
    // The local setting contains a second digest, never the reusable RPC hash.
    view(out,"credential","select k.id,k.organisation_id,k.issued_by,k.purpose,i.edition from private.company_integration_keys k
 cross join private.ciw_identity i join public.profiles p on p.id=k.issued_by and p.active
 where k.id=nullif(current_setting('luminovia.ciw_key',true),'')::uuid and k.purpose=current_setting('luminovia.ciw_purpose',true)
 and k.purpose in ('course-index','course-report','course-enrolment')
 and sha256(convert_to(encode(k.secret_hash,'hex'),'UTF8'))=decode(nullif(current_setting('luminovia.ciw_proof',true),''),'hex')
 and k.revoked_at is null and k.expires_at>clock_timestamp()
 and exists(select from public.user_roles u where u.user_id=p.id and
 ((i.edition='internal' and (u.role in ('owner','admin')
 or (u.role='management' and exists(select from public.role_permissions r where r.role=u.role and r.permission='organisations.manage'))
 or (u.role='client' and exists(select from public.client_organisation_memberships m where m.user_id=p.id and m.organisation_id=k.organisation_id and m.removed_at is null))))
 or (i.edition<>'internal' and u.role='admin' and exists(select from auth.users a where a.id=p.id and a.email_confirmed_at is not null)
 and exists(select from public.role_permissions r where r.role=u.role and r.permission='courses.manage'))))","select")?;
    view(
        out,
        "company",
        "select id from public.organisations where archived_at is null and id in(select organisation_id from private.ciw_credential)",
        "select,update(id)",
    )?;
    view(out,"key","select id,window_started_at,window_requests,last_used_at from private.company_integration_keys k
 where k.revoked_at is null and k.expires_at>clock_timestamp() and exists(select from private.ciw_credential c join private.ciw_company o on o.id=c.organisation_id
 where c.id=k.id and c.organisation_id=k.organisation_id and c.issued_by=k.issued_by and c.purpose=k.purpose)
 and sha256(convert_to(encode(k.secret_hash,'hex'),'UTF8'))=decode(nullif(current_setting('luminovia.ciw_proof',true),''),'hex')",
 "select,update(window_started_at,window_requests,last_used_at)")?;
    view(out,"scope","select c.*,nullif(current_setting('luminovia.ciw_run',true),'')::uuid course
 from private.ciw_credential c join private.ciw_key k on c.id=k.id
 where k.last_used_at=nullif(current_setting('luminovia.ciw_used',true),'')::timestamptz and k.window_requests between 1 and 60","select")?;
    view(out,"index","select r.id,t.title,r.time_zone from private.ciw_scope s join public.course_runs r on r.organisation_id=s.organisation_id
 join public.course_templates t on t.id=r.template_id where s.purpose='course-index' and r.archived_at is null and r.published","select")?;
    view(out,"run","select id,organisation_id from public.course_runs where archived_at is null and published and (id,organisation_id) in(
 select course,organisation_id from private.ciw_scope where purpose in ('course-report','course-enrolment'))","select,update(id)")?;
    view(
        out,
        "platform",
        "select singleton from private.platform_lms_settings where singleton and enabled and exists(select from private.ciw_scope where edition='internal')",
        "select,update(singleton)",
    )?;
    view(out,"premium","select organisation_id from private.company_premium_settings where enabled and activation and organisation_id in(
 select organisation_id from private.ciw_scope where edition='internal')","select,update(organisation_id)")?;
    view(out,"access","select s.* from private.ciw_scope s join private.ciw_run r on r.id=s.course and r.organisation_id=s.organisation_id
 where s.edition<>'internal' or (exists(select from private.ciw_platform) and exists(select from private.ciw_premium))","select")?;
    view(
        out,
        "sessions",
        "select course_run_id from public.course_sessions where course_run_id in(select course from private.ciw_access where purpose='course-report')",
        "select",
    )?;
    view(out,"report","select e.status from private.ciw_access a join public.course_enrolments e on e.course_run_id=a.course
 join public.profiles p on p.id=e.user_id and p.active where a.purpose='course-report' and e.status in ('enrolled','completed')
 and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 and exists(select from private.company_participant_memberships m where m.user_id=p.id and m.organisation_id=a.organisation_id and m.status='active')","select")?;
    enrolment(out, login)?;
    super::writers::install_capacity_worker(out, login)
}
fn enrolment(out: &mut impl Write, login: &str) -> io::Result<()> {
    view(out,"profile","select id from public.profiles where active and luminovia_user_id=current_setting('luminovia.ciw_person',true)
 and exists(select from private.ciw_access where purpose='course-enrolment')","select,update(id)")?;
    view(
        out,
        "role",
        "select user_id from public.user_roles where role='participant' and user_id in(select id from private.ciw_profile)",
        "select,update(user_id)",
    )?;
    view(out,"membership","select user_id from private.company_participant_memberships where status='active'
 and user_id in(select user_id from private.ciw_role) and organisation_id in(select organisation_id from private.ciw_access where purpose='course-enrolment')","select,update(user_id)")?;
    view(
        out,
        "target",
        "select a.course,m.user_id,a.issued_by,a.id key_id from private.ciw_access a cross join private.ciw_membership m where a.purpose='course-enrolment'",
        "select",
    )?;
    view(
        out,
        "prior",
        "select course_run_id,status from public.course_enrolments where (course_run_id,user_id) in(select course,user_id from private.ciw_target)",
        "select,update(course_run_id)",
    )?;
    view(out,"enrol","select course_run_id,user_id,status,enrolled_by from public.course_enrolments where status='enrolled'
 and (course_run_id,user_id,enrolled_by) in(select course,user_id,issued_by from private.ciw_target)","select,insert")?;
    let rows = "select actor_id,action,resource_id,details from public.audit_events where action='course.enrolment.changed' and details->>'status'='enrolled'
 and (actor_id,resource_id,details->>'user_id',details->>'integration_key_id') in(select issued_by,course,user_id::text,key_id::text from private.ciw_target)";
    view(out, "audit", rows, "insert")?;
    super::audit_producers::INTEGRATION.source(
        out,
        login,
        "private.ciw_journal_source",
        rows,
        luminovia_backend::admin_activity::INTEGRATION,
    )?;
    view(
        out,
        "rooms",
        "select id from public.chat_rooms where kind='participant_course' and course_run_id in(select course_run_id from private.ciw_enrol)",
        "select,update(id)",
    )?;
    for (name, table, fields, rights) in [
        (
            "origins",
            "private.participant_chat_origins",
            "assignment,manual,unknown",
            "select,insert,update(assignment,manual,unknown)",
        ),
        (
            "members",
            "public.chat_members",
            "joined_at,removed_at",
            "select,insert(room_id,user_id),update(joined_at,removed_at)",
        ),
    ] {
        view(
            out,
            name,
            &format!(
                "select room_id,user_id,{fields} from {table} where room_id in(select id from private.ciw_rooms) and user_id in(select user_id from private.ciw_enrol)"
            ),
            rights,
        )?;
    }
    Ok(())
}
