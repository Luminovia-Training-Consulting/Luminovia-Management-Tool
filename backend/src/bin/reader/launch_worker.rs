//! Offline provisioning for a dedicated NOINHERIT LTI worker login.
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
        "create or replace view private.lw_{name} with (security_barrier=true) as {rows}{check};
 revoke all on private.lw_{name} from public,anon,authenticated,service_role;
 grant {rights} on private.lw_{name} to service_role;"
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
            "invalid LTI worker login",
        ));
    }
    view(out,"identity",&format!("select installation_id,edition from private.installation_identity
 where singleton and session_user='{login}'::name and current_user='service_role' and current_setting('role',true)='service_role'
 and installation_id=nullif(current_setting('luminovia.lti_installation',true),'')::uuid"),"select,update(installation_id)")?;
    view(
        out,
        "request",
        "select i.edition,i.installation_id,current_setting('luminovia.lti_operation',true) op,
 nullif(current_setting('luminovia.lti_deployment',true),'')::uuid deployment,
 decode(nullif(current_setting('luminovia.lti_proof',true),''),'hex') proof,
 nullif(current_setting('luminovia.lti_item',true),'')::uuid item,
 nullif(current_setting('luminovia.lti_subject',true),'')::uuid subject
 from private.lw_identity i",
        "select",
    )?;
    view(
        out,
        "course",
        r#"select c.id,c.organisation_id,q.* from private.lw_request q cross join public.course_runs c
 join public.organisations o on o.id=c.organisation_id and o.archived_at is null
 where c.archived_at is null and ((q.edition='internal' and exists(select from private.platform_lms_settings s where s.singleton and s.enabled)
 and exists(select from private.company_premium_settings p where p.organisation_id=o.id and p.enabled and p.activation))
 or (q.edition<>'internal' and exists(select from private.installation_verified_licence l join private.academy_course_access a using(installation_id)
 where l.installation_id=q.installation_id and l.starts_at<=statement_timestamp() and statement_timestamp()<l.expires_at
 and l.terms->>'release_commit'=a.release_commit and l.terms->'modules' is distinct from '["lms-standard"]'::jsonb)))
 and ((q.op='register' and exists(select from private.lti_registration_grants g where g.run_id=c.id and g.token_hash=q.proof and g.expires_at>clock_timestamp()))
 or (q.op<>'register' and exists(select from private.lti_course_registrations r where r.run_id=c.id and r.active and r.tool_public_key is not null
 and ((q.op='lookup' and r.client_id=current_setting('luminovia.lti_client',true) and (q.deployment is null or q.deployment=r.id))
 or (q.op<>'lookup' and q.deployment=r.id)))))"#,
        "select",
    )?;
    view(out,"tool","select id,run_id,version,context_id,target_uri,deep_link_uri,ags_enabled,nrps_enabled,tool_public_key,registration_scopes
 from private.lti_course_registrations t where t.active and t.tool_public_key is not null
 and exists(select from private.lw_course c where c.id=t.run_id and
 ((c.op='lookup' and t.client_id=current_setting('luminovia.lti_client',true) and (c.deployment is null or c.deployment=t.id))
 or (t.id=c.deployment and (c.op='issue' or (c.op='receive' and t.deep_link_uri is not null)
 or exists(select from private.lti_service_tokens k where k.registration_id=t.id and k.registration_version=t.version
 and k.token_hash=c.proof and k.expires_at>statement_timestamp() and (
 (c.op='roster' and t.nrps_enabled and 'https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly'=any(k.scopes))
 or (t.ags_enabled and ((c.op in ('read','list') and 'https://purl.imsglobal.org/spec/lti-ags/scope/lineitem.readonly'=any(k.scopes))
 or (c.op in ('create','update','delete','read','list') and 'https://purl.imsglobal.org/spec/lti-ags/scope/lineitem'=any(k.scopes))
 or (c.op='score' and 'https://purl.imsglobal.org/spec/lti-ags/scope/score'=any(k.scopes))
 or (c.op='results' and 'https://purl.imsglobal.org/spec/lti-ags/scope/result.readonly'=any(k.scopes))))))))))","select,update(id)")?;
    view(
        out,
        "authorized",
        "select c.*,t.version from private.lw_tool t join private.lw_course c on c.id=t.run_id and c.deployment=t.id where c.op<>'lookup'",
        "select",
    )?;
    let definitions = [
        (
            "assertions",
            "*",
            "private.lti_tool_assertions",
            "registration_id in(select deployment from private.lw_authorized where op='issue')",
            "select,insert,delete",
        ),
        (
            "tokens",
            "token_hash,registration_id,registration_version,scopes,expires_at",
            "private.lti_service_tokens",
            "registration_id in(select deployment from private.lw_authorized where op='issue')",
            "select,insert,delete",
        ),
        (
            "stage",
            "id,responded,selection,portal_origin",
            "private.lti_deep_link_selections s",
            "exists(select from private.lw_authorized a where a.op='receive' and a.deployment=s.registration_id and a.version=s.registration_version and a.proof=s.data_hash and s.expires_at>clock_timestamp())",
            "select,update(responded,selection)",
        ),
        (
            "links",
            "id,target_uri,custom",
            "private.lti_resource_links",
            "active and registration_id in(select deployment from private.lw_authorized where op in ('roster','create','update'))",
            "select,update(id)",
        ),
        (
            "items",
            "id,registration_id,resource_link_id,label,score_maximum,resource_id,tag,starts_at,ends_at,archived_at",
            "private.lti_ags_lineitems m",
            "exists(select from private.lw_authorized a where a.deployment=m.registration_id and (a.op in ('list','create') or (a.op in ('update','delete','read','score','results') and m.id=a.item)))",
            "select,update(registration_id)",
        ),
        (
            "results",
            "registration_id,line_item_id,subject_id,source_at,score_ratio,activity_progress,grading_progress,comment",
            "private.lti_ags_results g",
            "exists(select from private.lw_authorized a join private.lti_ags_lineitems m on m.registration_id=a.deployment and m.id=a.item and m.archived_at is null where g.registration_id=a.deployment and g.line_item_id=a.item and (a.op='results' or (a.op='score' and a.subject=g.subject_id)))",
            "select",
        ),
        (
            "subjects",
            "registration_id,user_id,subject_id",
            "private.lti_subjects s",
            "exists(select from private.lw_authorized a where s.registration_id=a.deployment and (a.op in ('roster','results') or (a.op='score' and a.subject=s.subject_id)))",
            "select,update(registration_id)",
        ),
    ];
    for (name, columns, table, filter, rights) in definitions {
        view(
            out,
            name,
            &format!("select {columns} from {table} where {filter}"),
            rights,
        )?;
    }
    roster(out)?;
    view(out,"new_subjects","select registration_id,user_id from private.lw_subjects where current_setting('luminovia.lti_operation',true)='roster'
        and (user_id in(select user_id from private.lw_learners) or user_id in(select user_id from private.lw_teachers))","select,insert")?;
    view(
        out,
        "new_items",
        "select * from private.lw_items where current_setting('luminovia.lti_operation',true)='create' and archived_at is null",
        "select,insert(label,score_maximum,resource_id,tag,starts_at,ends_at,registration_id,resource_link_id)",
    )?;
    view(
        out,
        "edit_items",
        "select * from private.lw_items where current_setting('luminovia.lti_operation',true)='update' and archived_at is null",
        "select,update(label,score_maximum,resource_id,tag,starts_at,ends_at)",
    )?;
    view(
        out,
        "retire_items",
        "select archived_at from private.lw_items where current_setting('luminovia.lti_operation',true)='delete'",
        "select,update(archived_at)",
    )?;
    view(out,"scores","select * from private.lw_results where current_setting('luminovia.lti_operation',true)='score'
        and exists(select from private.lw_learner_profile) and exists(select from private.lw_learner_role)
        and exists(select from private.lw_membership) and exists(select from private.lw_enrolment)",
        "select,insert,update(source_at,score_ratio,activity_progress,grading_progress,comment)")?;
    registration(out)
}
fn roster(out: &mut impl Write) -> io::Result<()> {
    view(out,"learners","select e.user_id from private.lw_authorized a join public.course_enrolments e on e.course_run_id=a.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id and p.active
 join public.user_roles u on u.user_id=p.id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=a.organisation_id and m.status='active'
 where a.op in ('results','roster')","select")?;
    view(out,"teachers","select j.lecturer_id user_id from private.lw_authorized a join public.jobs b on b.course_run_id=a.id
 join public.job_claims j on j.job_id=b.id and j.status='confirmed'
 join public.profiles p on p.id=j.lecturer_id and p.active
 join public.user_roles u on u.user_id=p.id and u.role in ('lecturer','senior_lecturer')
 where a.op='roster' and not exists(select from private.company_lecturer_blocks x where x.organisation_id=a.organisation_id and x.lecturer_id=p.id and x.blocked)
 and (a.edition='internal' or exists(select from private.academy_course_instructors t where t.course_id=a.id and t.instructor_id=p.id and t.claim_id=j.id and t.released_at is null))","select")?;
    view(
        out,
        "subject",
        "select a.id,a.organisation_id,s.user_id from private.lw_authorized a join private.lw_subjects s on a.deployment=s.registration_id and a.subject=s.subject_id where a.op='score'",
        "select",
    )?;
    for (name, table, col, filter) in [
        (
            "learner_profile",
            "public.profiles",
            "id",
            "active and id in(select user_id from private.lw_subject)",
        ),
        (
            "learner_role",
            "public.user_roles",
            "user_id",
            "role='participant' and user_id in(select user_id from private.lw_subject)",
        ),
        (
            "membership",
            "private.company_participant_memberships",
            "user_id",
            "status='active' and (user_id,organisation_id) in(select user_id,organisation_id from private.lw_subject)",
        ),
        (
            "enrolment",
            "public.course_enrolments",
            "user_id",
            "status in ('enrolled','completed') and (user_id,course_run_id) in(select user_id,id from private.lw_subject)",
        ),
    ] {
        view(
            out,
            name,
            &format!("select {col} from {table} where {filter}"),
            &format!("select,update({col})"),
        )?;
    }
    Ok(())
}
fn registration(out: &mut impl Write) -> io::Result<()> {
    for (name, table, col, filter) in [
        (
            "run",
            "public.course_runs",
            "id",
            "archived_at is null and id in(select id from private.lw_course where op='register')",
        ),
        (
            "platform",
            "private.platform_lms_settings",
            "singleton",
            "singleton and enabled and exists(select from private.lw_course where edition='internal' and op='register')",
        ),
        (
            "org",
            "public.organisations",
            "id",
            "archived_at is null and id in(select organisation_id from private.lw_course where op='register')",
        ),
        (
            "premium",
            "private.company_premium_settings",
            "organisation_id",
            "enabled and activation and organisation_id in(select organisation_id from private.lw_course where edition='internal' and op='register')",
        ),
    ] {
        view(
            out,
            name,
            &format!("select {col} from {table} where {filter}"),
            &format!("select,update({col})"),
        )?;
    }
    view(out,"grant","select run_id,actor,session_id,provider_origin,jwks_uri,verification_key,allow_roster,allow_grades
 from private.lti_registration_grants g where g.expires_at>clock_timestamp() and exists(select from private.lw_course c where c.op='register' and c.proof=g.token_hash and c.id=g.run_id)","select,delete,update(run_id)")?;
    writeln!(
        out,
        r"select to_regclass('auth.sessions') is not null as native_sessions \gset
\if :native_sessions"
    )?;
    view(
        out,
        "session",
        "select id from auth.sessions where (id,user_id) in(select session_id,actor from private.lw_grant) and (not_after is null or not_after>clock_timestamp())",
        "select,update(id)",
    )?;
    writeln!(out, r"\else")?;
    view(out, "session", "select null::uuid id where false", "select")?;
    writeln!(out, r"\endif")?;
    view(
        out,
        "profile",
        "select id from public.profiles where active and id in(select actor from private.lw_grant)",
        "select,update(id)",
    )?;
    view(
        out,
        "roles",
        "select role from public.user_roles where user_id in(select actor from private.lw_grant)",
        "select,update(role)",
    )?;
    view(out,"manager","select g.actor,g.run_id,g.verification_key from private.lw_grant g join private.lw_session s on s.id=g.session_id
 join private.lw_profile p on p.id=g.actor where exists(select from private.lw_roles u join public.role_permissions r on r.role=u.role where r.permission='courses.manage')","select")?;
    view(
        out,
        "existing",
        "select id from private.lti_course_registrations where run_id in(select run_id from private.lw_manager)",
        "select",
    )?;
    view(out,"pending","select id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active,tool_public_key,nrps_enabled,ags_enabled,deep_link_uri,registration_scopes
 from private.lti_course_registrations t where not t.active and exists(select from private.lw_manager m where m.run_id=t.run_id and m.verification_key=t.tool_public_key)","select,insert")?;
    view(out,"audit","select actor_id,action,resource_id,details from public.audit_events where action='course.lti_dynamic_registration_staged'
 and (actor_id,resource_id) in(select actor,run_id from private.lw_manager)","insert")?;
    Ok(())
}
