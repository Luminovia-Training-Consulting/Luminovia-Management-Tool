//! Optional offline provisioning. Invoke in a migration transaction only after
//! deploying the accounts worker. Never use a PostgREST or portal login.
use std::io::{self, Write};

/// Share the exact projection text with the offline mode comparison.
/// The CLI validates the login before either statement is emitted.
pub(super) fn scope(login: &str, provision_profiles: bool) -> String {
    format!(
        r#" select i.installation_id,i.edition,
 current_setting('luminovia.identity_op',true) op,
 nullif(current_setting('luminovia.identity_request',true),'')::uuid request_id,
 nullif(current_setting('luminovia.identity_invite',true),'')::uuid invitation,
 nullif(current_setting('luminovia.identity_actor',true),'')::uuid actor,
 nullif(current_setting('luminovia.identity_user',true),'')::uuid target,
 nullif(current_setting('luminovia.identity_org',true),'')::uuid org,
 nullif(current_setting('luminovia.identity_course',true),'')::uuid course,
 current_setting('luminovia.identity_mail',true) mail,
 {provision_profiles} as provision_profiles
 from private.installation_identity i where i.singleton
 and session_user='{login}'::name and current_user=session_user
 and current_setting('transaction_isolation')='serializable'
 and i.installation_id=nullif(current_setting('luminovia.identity_installation',true),'')::uuid
 and ((i.edition='internal' and current_setting('luminovia.identity_op',true) in('creation','invitation','claim','dispatch'))
 or (i.edition<>'internal' and current_setting('luminovia.identity_op',true) in('academy','reject','reserve')))"#
    )
}

pub(crate) fn service_views(
    out: &mut impl Write,
    login: &str,
    provision_profiles: bool,
) -> io::Result<()> {
    if login.len() > 63
        || !login.starts_with(|c: char| c.is_ascii_lowercase())
        || !login
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        || matches!(
            login,
            "anon"
                | "authenticated"
                | "postgres"
                | "service_role"
                | "supabase_admin"
                | "authenticator"
        )
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid identity worker login",
        ));
    }
    if !provision_profiles {
        super::profile_handoff::require_signup(out)?;
    }
    let scope = scope(login, provision_profiles);
    writeln!(
        out,
        r#"select (case when (not exists(select from pg_roles where rolname='{login}' and rolcanlogin and not (rolsuper or rolcreaterole or rolcreatedb or rolinherit or rolreplication or rolbypassrls))
 or exists(select from pg_auth_members m join pg_roles r on r.oid in(m.member,m.roleid) where r.rolname='{login}')) then '' else '{login}' end)::regrole;
select (case when (not exists(select from pg_trigger where tgrelid='private.account_creation_requests'::regclass and tgname='account_creation_participant_placement' and tgfoid='private.finalise_participant_placement()'::regprocedure and tgenabled='O')
 or not exists(select from pg_trigger where tgrelid='private.company_participant_memberships'::regclass and tgname='company_participant_class_origin' and tgfoid='private.resolve_invited_participant_class()'::regprocedure and tgenabled='O')) then '' else '{login}' end)::regrole;
 grant usage on schema private to "{login}";
 create or replace view private.identity_scope with (security_barrier=true) as {scope};
 revoke all on private.identity_scope from public,anon,authenticated,service_role;
 grant select on private.identity_scope to "{login}";"#
    )?;
    let facts = [
        (
            "authority",
            "select r.role,p.permission from public.user_roles r join public.role_permissions p using(role) join private.identity_scope s on s.actor=r.user_id",
        ),
        (
            "setup",
            "select true pending from private.account_password_setup p join private.identity_scope s on s.actor=p.user_id",
        ),
        (
            "licence",
            "select l.starts_at,l.expires_at,l.terms->>'release_commit' licensed,a.release_commit installed from private.installation_verified_licence l join private.academy_course_access a using(installation_id) join private.identity_scope s using(installation_id) where s.edition<>'internal'",
        ),
        (
            "seat_facts",
            super::academy::seat_facts!(
                r#"select s.installation_id,null::uuid member_id,
 (l.terms#>>'{limits,seat_count}')::bigint seat_limit
 from private.identity_scope s join private.installation_verified_licence l using(installation_id)
 join private.academy_course_access a using(installation_id)
 where s.op='reserve' and l.terms->>'release_commit'=a.release_commit
 and l.starts_at<=statement_timestamp() and statement_timestamp()<l.expires_at"#
            ),
        ),
        // One hour is the visibility ceiling on request history. Keep it
        // independent of any caller-supplied timestamp. Older rows are only
        // visible for the matching unresolved destination, never as a history.
        (
            "recent",
            r#"select q.actor_id=s.actor own,q.email=s.mail destination,q.installation_id=s.installation_id local_installation,q.created_at,q.mode,q.status
 from private.academy_account_requests q cross join private.identity_scope s where s.op='reserve' and
 ((q.created_at>statement_timestamp()-interval '1 hour' and (q.actor_id=s.actor or q.email=s.mail or q.installation_id=s.installation_id))
 or (q.email=s.mail and q.status in ('reserved','cleanup')))"#,
        ),
        (
            "pending",
            r#"select m.invitation_id,m.link_request_id,i.status invitation_status,i.created_at,l.status link_status,l.expires_at
 from private.company_participant_memberships m join private.identity_scope s on s.org=m.organisation_id and s.target=m.user_id
 left join public.invitation_requests i on i.id=m.invitation_id and i.requested_role='participant'
 left join private.company_participant_link_requests l on l.id=m.link_request_id where s.op='creation'"#,
        ),
    ];
    for (name, body) in facts {
        writeln!(
            out,
            r#"create or replace view private.identity_{name} with (security_barrier=true) as {body};
 revoke all on private.identity_{name} from public,anon,authenticated,service_role;
 grant select on private.identity_{name} to "{login}";"#
        )?;
    }
    let definitions = [
        (
            "pin",
            "installation_id",
            "private.installation_identity",
            "singleton and installation_id in(select installation_id from private.identity_scope)",
            "select,update(lock_only)",
        ),
        (
            "semaphore",
            "revision",
            "private.academy_seat_revision",
            "singleton and exists(select from private.identity_scope where op in('reserve','academy'))",
            "select,update(revision)",
        ),
        (
            "platform",
            "enabled",
            "private.platform_lms_settings",
            "singleton and exists(select from private.identity_scope where op in('invitation','creation'))",
            "select,update(lock_only)",
        ),
        (
            "creation",
            "id,actor_id,email,display_name,requested_role,organisation_id,status,auth_user_id,participant_organisation_id,participant_class_id",
            "private.account_creation_requests",
            "id in(select request_id from private.identity_scope where op='creation')",
            "select,update(status,auth_user_id)",
        ),
        (
            "invitation",
            "id,actor_id,email,display_name,requested_role,organisation_id,idempotency_key,status,auth_user_id,completed_at,delivery_rejected",
            "public.invitation_requests",
            "id in(select invitation from private.identity_scope where op in('invitation','claim'))",
            "select,update(status,auth_user_id,completed_at,delivery_rejected)",
        ),
        (
            "dispatch",
            "id,invitation_id,organisation_id,class_id,delivery_class_bound,status",
            "private.company_participant_invitation_dispatches",
            "id in(select request_id from private.identity_scope where op in('claim','dispatch')) or invitation_id in(select invitation from private.identity_scope where op='invitation')",
            "select,update(status)",
        ),
        (
            "academy",
            "id,installation_id,actor_id,request_id,email,display_name,role,organisation_id,mode,company_invitation,status,delivery_course_bound,delivery_course_id,delivery_rejected,user_id,created_at",
            "private.academy_account_requests",
            "exists(select from private.identity_scope s where s.installation_id=academy_account_requests.installation_id and ((s.op in('academy','reject') and s.request_id=academy_account_requests.id) or (s.op='reserve' and s.actor=actor_id and s.request_id=academy_account_requests.request_id)))",
            "select,update(status,user_id,delivery_rejected)",
        ),
        (
            "reserve",
            "id,installation_id,actor_id,request_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id",
            "private.academy_account_requests",
            "role='participant' and mode='invite' and company_invitation and delivery_course_bound and (installation_id,actor_id,request_id,email,organisation_id,delivery_course_id) in(select installation_id,actor,request_id,mail,org,course from private.identity_scope where op='reserve')",
            "select(id),insert(installation_id,actor_id,request_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id)",
        ),
        (
            "users",
            "id,email,email_confirmed_at,created_at",
            "auth.users",
            "exists(select from private.identity_scope s where users.id in(s.actor,s.target) or (s.op in('reserve','academy','reject') and lower(users.email)=s.mail))",
            "select,update(lock_only)",
        ),
        (
            "profile",
            "id,active,display_name,luminovia_user_id",
            "public.profiles",
            "exists(select from private.identity_scope s where profiles.id in(s.actor,s.target))",
            "select,update(display_name)",
        ),
        (
            "roles",
            "user_id,role",
            "public.user_roles",
            "exists(select from private.identity_scope s where user_id in(s.actor,s.target))",
            "select,update(lock_only)",
        ),
        (
            "assign",
            "user_id,role",
            "public.user_roles",
            r#"role in('admin','management','senior_lecturer','lecturer','client','participant','guest') and exists(
 select from private.identity_scope s join auth.users u on u.id=s.target
 where user_roles.user_id=s.target and (
 (s.op='academy' and exists(select from private.academy_account_requests a where a.id=s.request_id and a.installation_id=s.installation_id
 and a.actor_id=s.actor and a.status='reserved' and a.role=user_roles.role and lower(u.email)=a.email and u.created_at>=a.created_at))
 or (s.op='creation' and exists(select from private.account_creation_requests c where c.id=s.request_id and c.actor_id=s.actor
 and c.status='reserved' and c.requested_role=user_roles.role and lower(u.email)=c.email))
 or (s.op='invitation' and exists(select from public.invitation_requests i where i.id=s.invitation and i.actor_id=s.actor
 and i.status='reserved' and i.requested_role=user_roles.role and lower(u.email)=i.email))))"#,
            "insert",
        ),
        (
            "org",
            "id",
            "public.organisations",
            "archived_at is null and id in(select org from private.identity_scope)",
            "select,update(lock_only)",
        ),
        (
            "course",
            "id,organisation_id",
            "public.course_runs",
            "archived_at is null and id in(select course from private.identity_scope where op in('reserve','academy'))",
            "select,update(lock_only)",
        ),
        (
            "class",
            "id,organisation_id",
            "private.course_classes",
            "organisation_id in(select org from private.identity_scope where op in('invitation','creation'))",
            "select,update(lock_only)",
        ),
        (
            "client",
            "user_id,organisation_id,removed_at",
            "public.client_organisation_memberships",
            "exists(select from private.identity_scope s where s.org=organisation_id and user_id in(s.actor,s.target))",
            "select,insert(user_id,organisation_id),update(removed_at)",
        ),
        (
            "membership",
            "organisation_id,user_id,status,link_request_id,invitation_id,invited_by,class_id,joined_at,removed_at,version",
            "private.company_participant_memberships",
            "(organisation_id,user_id) in(select org,target from private.identity_scope where op in('creation','academy','invitation'))",
            "select,insert,update(status,link_request_id,invitation_id,invited_by,class_id,joined_at,removed_at,version)",
        ),
        (
            "link",
            "id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at",
            "private.company_participant_link_requests",
            "(organisation_id,requested_by,target_user_id) in(select org,actor,target from private.identity_scope where op in('creation','academy'))",
            "select,insert(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            "actor_id in(select actor from private.identity_scope) and action in('account.created','invitation.sent','invitation.failed','academy.account.created','company.participant_placement_saved')",
            "insert",
        ),
    ];
    for (name, columns, table, restriction, permissions) in definitions {
        if name == "audit" {
            super::audit_producers::IDENTITY.source(
                out,
                login,
                "private.identity_journal_source",
                &format!("select {columns} from {table} where {restriction}"),
                luminovia_backend::admin_activity::IDENTITY,
            )?;
        }
        // SELECT FOR SHARE requires UPDATE on a column. Expose a computed
        // column for this purpose so that locks never confer write access.
        let lock = if permissions.contains("lock_only") {
            ",true as lock_only"
        } else {
            ""
        };
        writeln!(
            out,
            r#"create or replace view private.identity_{name} with (security_barrier=true) as select {columns}{lock} from {table} where {restriction} with local check option;
 revoke all on private.identity_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.identity_{name} to "{login}";"#
        )?;
    }
    super::role_admission::identity(out, login)?;
    super::password_facts::install(out, login)?;
    // Preserve all legacy paths. The dedicated login owns the two placement
    // transitions in Rust only when the exact tenant and target are bound.
    writeln!(
        out,
        r#"create or replace trigger account_creation_participant_placement after update of status on private.account_creation_requests for each row
 when (old.status='reserved' and new.status='created' and new.participant_organisation_id is not null and
 not coalesce(session_user='{login}'::name and current_user=session_user and current_setting('luminovia.identity_op',true)='creation'
 and new.id::text=current_setting('luminovia.identity_request',true) and new.auth_user_id::text=current_setting('luminovia.identity_user',true)
 and new.participant_organisation_id::text=current_setting('luminovia.identity_org',true),false))
 execute function private.finalise_participant_placement();
 create or replace trigger company_participant_class_origin before insert or update of status,invitation_id on private.company_participant_memberships for each row
 when (not coalesce(session_user='{login}'::name and current_user=session_user and current_setting('luminovia.identity_op',true)='invitation'
 and new.status='pending' and new.invitation_id::text=current_setting('luminovia.identity_invite',true)
 and new.user_id::text=current_setting('luminovia.identity_user',true) and new.organisation_id::text=current_setting('luminovia.identity_org',true),false))
 execute function private.resolve_invited_participant_class();"#
    )
}
