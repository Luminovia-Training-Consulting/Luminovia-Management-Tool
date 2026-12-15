#[path = "mail_worker/preparation.rs"]
mod preparation;
#[path = "mail_worker/reminder_channels.rs"]
mod reminder_channels;
#[path = "mail_worker/reminder_delivery.rs"]
mod reminder_delivery;
#[path = "mail_worker/reminder_outbox.rs"]
mod reminder_outbox;
#[path = "mail_worker/reminders.rs"]
mod reminders;
// Dedicated relay/notification worker. No routes or authenticated grants.
use std::io::{self, Write};
pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    if login.is_empty()
        || login.len() > 63
        || !login.starts_with(|c: char| c.is_ascii_lowercase())
        || !login
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        || matches!(
            login,
            "anon"
                | "postgres"
                | "supabase_admin"
                | "authenticated"
                | "authenticator"
                | "service_role"
        )
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid mail worker login",
        ));
    }
    writeln!(
        out,
        r#"begin;
 set local search_path=pg_catalog;
 set local lock_timeout='5s';
 select (case when (not exists(select from pg_roles r where r.rolname='{login}' and r.rolcanlogin
 and not(r.rolsuper or r.rolinherit or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and pg_has_role(r.oid,'service_role','SET')
 and not exists(select from pg_auth_members m where m.member=r.oid and
 (m.roleid<>'service_role'::regrole or m.admin_option or m.inherit_option))
 and not has_table_privilege(r.oid,'vault.decrypted_secrets','SELECT')
 and not has_table_privilege(r.oid,'vault.secrets','UPDATE,INSERT,DELETE'))) then '' else '{login}' end)::regrole;
 create or replace view private.relay_scope with (security_barrier=true) as
 select i.edition='internal' internal,
 case when i.edition='internal' then 'active' when v.terms->>'release_commit'=a.release_commit and v.starts_at<=statement_timestamp() and
 ((current_setting('luminovia.relay_period',true)='active' and statement_timestamp()<v.expires_at)
 or (current_setting('luminovia.relay_period',true)='grace' and statement_timestamp()>=v.expires_at
 and statement_timestamp()<v.grace_until)) then current_setting('luminovia.relay_period',true) end licence,
 a.release_commit,current_setting('luminovia.relay_operation',true) operation,
 nullif(current_setting('luminovia.relay_target',true),'')::uuid target,
 nullif(current_setting('luminovia.relay_token',true),'')::uuid token,
 v.starts_at,v.expires_at,v.grace_until,v.terms->>'release_commit'=a.release_commit release_matches
 from private.installation_identity i
 left join private.academy_course_access a using(installation_id)
 left join private.installation_verified_licence v using(installation_id)
 where i.singleton and i.installation_id=nullif(current_setting('luminovia.relay_installation',true),'')::uuid
 and session_user='{login}'::name and current_user='service_role' and current_setting('role',true)='service_role';
 revoke all on private.relay_scope from public,anon,authenticated,service_role;
 grant select on private.relay_scope to service_role;"#
    )?;
    for (name, rows) in [
        (
            "config",
            r#"select c.version,c.smtp_enabled,c.imap_enabled,c.smtp_secret_id is not null configured
 from private.mail_transport_settings c where singleton and exists(select from private.relay_scope)"#,
        ),
        (
            "admin",
            r#"select t.id from private.relay_scope s join private.mail_connection_tests t on t.id=s.target
 join public.profiles p on p.id=t.requested_by and p.active join auth.users u on u.id=p.id and u.email_confirmed_at is not null
 join public.user_roles r on r.user_id=p.id and r.role='admin'
 where s.operation='claim' and exists(select from public.role_permissions where role='admin' and permission='courses.manage')
 and exists(select from public.role_permissions where role='admin' and permission='mail.settings.manage')"#,
        ),
        (
            "credentials",
            r#"select c.version,c.smtp_host host,c.smtp_port port,c.smtp_security security,
 c.smtp_sender_email sender_email,c.smtp_sender_name sender_name,
 v.decrypted_secret::jsonb->>'username' username,v.decrypted_secret::jsonb->>'password' password
 from private.relay_scope s cross join private.mail_transport_settings c
 join vault.decrypted_secrets v on v.id=c.smtp_secret_id
 where c.singleton and c.smtp_enabled and (s.operation='transport' and s.licence in('active','grace')
 or (s.operation='claim' and (s.internal or (s.licence='active' and exists(select from private.relay_admin)))
 and exists(select from private.mail_connection_tests t where t.id=s.target and t.settings_version=c.version
 and t.status='running' and t.protocol='smtp' and t.expires_at>now())))
 union all select c.version,c.imap_host,c.imap_port,c.imap_security,null,null,
 v.decrypted_secret::jsonb->>'username',v.decrypted_secret::jsonb->>'password'
 from private.relay_scope s cross join private.mail_transport_settings c
 join vault.decrypted_secrets v on v.id=c.imap_secret_id
 where c.singleton and c.imap_enabled and s.operation='claim' and s.internal
 and exists(select from private.mail_connection_tests t where t.id=s.target and t.settings_version=c.version
 and t.status='running' and t.protocol='imap' and t.expires_at>now())"#,
        ),
    ] {
        writeln!(
            out,
            "create or replace view private.relay_{name} with (security_barrier=true) as {rows};
 revoke all on private.relay_{name} from public,anon,authenticated,service_role;
 grant select on private.relay_{name} to service_role;"
        )?;
    }
    for (name, fields, table, restriction, permissions) in [
        (
            "installation",
            "singleton",
            "private.installation_identity",
            "singleton and exists(select from private.relay_scope where operation='claim')",
            "select,update(singleton)",
        ),
        (
            "test",
            "id,protocol,requested_by,status,settings_version,expires_at,finished_at,error_code",
            "private.mail_connection_tests",
            "id in(select target from private.relay_scope where operation in('claim','complete'))",
            "select,update(status,error_code,finished_at)",
        ),
        (
            "profile",
            "id",
            "public.profiles",
            "active and id in(select requested_by from private.relay_test)",
            "select,update(id)",
        ),
        (
            "roles",
            "role,user_id",
            "public.user_roles",
            "user_id in(select requested_by from private.relay_test)",
            "select,update(user_id)",
        ),
        (
            "audit",
            "actor_id,settings_version,action,details",
            "private.mail_configuration_audit",
            "(actor_id,settings_version,action) in(select requested_by,settings_version,protocol||'_tested' from private.relay_test where status in('failed','succeeded'))",
            "insert",
        ),
        (
            "activity",
            "id,action,created_at",
            "private.administration_activity",
            "exists(select from private.relay_scope where operation='activity') and action in('mail.auth.accepted','mail.auth.failed','mail.auth.uncertain')",
            "insert",
        ),
        (
            "email",
            "id,state,available_at,attempts,lease_token,lease_until,last_outcome,finished_at,error_code,academy_release_commit,academy_authorized_at",
            "private.notification_email_outbox",
            "exists(select from private.relay_scope s where (s.operation='lease_email' and (s.internal or (s.licence='active' and s.release_commit is not null and exists(select from private.relay_config where smtp_enabled and configured)))) or (s.operation in('finish_email','prepare_email','authorize_email') and id=s.target and lease_token=s.token))",
            "select,update(state,available_at,attempts,lease_token,lease_until,last_outcome,finished_at,error_code,academy_authorized_at)",
        ),
        (
            "push",
            "id,state,available_at,attempts,lease_token,lease_until,last_outcome,finished_at,error_code,subscription_id,subscription_generation",
            "private.notification_push_outbox",
            "exists(select from private.relay_scope s where s.internal and (s.operation='lease_push' or (s.operation in('finish_push','prepare_push') and id=s.target and lease_token=s.token)))",
            "select,update(state,available_at,attempts,lease_token,lease_until,last_outcome,finished_at,error_code)",
        ),
        (
            "subscriptions",
            "id,active,updated_at,consent_generation",
            "private.push_subscriptions",
            "exists(select from private.relay_scope where operation='finish_push')
             and exists(select from private.relay_push delivery where delivery.state='sending'
                and delivery.subscription_id=push_subscriptions.id
                and (delivery.subscription_generation=push_subscriptions.consent_generation
                 or (not push_subscriptions.active and push_subscriptions.consent_generation::text=
                       current_setting('luminovia.relay_advance',true))))",
            "select,update(active,updated_at,consent_generation)",
        ),
    ] {
        writeln!(out,"create or replace view private.relay_{name} with (security_barrier=true) as select {fields} from {table} where {restriction} with local check option;
 revoke all on private.relay_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.relay_{name} to service_role;")?;
    }
    writeln!(
        out,
        "comment on view private.relay_subscriptions is 'Luminovia Rust push relay v1 {login}';"
    )?;
    preparation::views(out)?;
    reminders::views(out)?;
    reminder_delivery::views(out, login)?;
    reminder_channels::views(out)?;
    reminder_outbox::views(out)?;
    super::delivery_events::install(out, login, true)?;
    super::activity_facts::worker_transitions::install(out, login, true)?;
    writeln!(out, "commit;")
}
