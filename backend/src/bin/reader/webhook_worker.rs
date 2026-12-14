//! Private dispatcher. No public grants, raw integration keys, destination
//! URLs or cross-installation credentials. Signing material is available only
//! for the currently leased delivery, during the prepare call.
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"select (case when exists(
 select from pg_roles r where r.rolname='{login}' and r.rolcanlogin
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and not has_table_privilege(r.oid,'private.company_course_webhooks','SELECT,UPDATE,DELETE')
 and not has_table_privilege(r.oid,'private.company_course_webhook_deliveries','SELECT,UPDATE,DELETE')
 and not has_schema_privilege(r.oid,'private','CREATE'))
 then '{login}' else '' end)::regrole;
 grant usage on schema private to "{login}";"#
    )?;
    let scope=format!("session_user='{login}'::name and current_user=session_user and exists(
 select from private.installation_identity i where i.singleton and i.installation_id=nullif(current_setting('luminovia.webhook_installation',true),'')::uuid)");
    // The row-locked projection has only the fields needed for leasing, expiry
    // and completion. No event payload, foreign key or recipient can be changed.
    for (name, query, grants) in [
        (
            "queue",
            r#"select d.id,d.subscription_id,d.available_at,d.occurred_at,d.state,d.lease_token,d.attempts
 from private.company_course_webhook_deliveries d"#,
            "select,update(available_at,state,lease_token,attempts)",
        ),
        (
            "stale",
            r#"select d.id,d.occurred_at from private.company_course_webhook_deliveries d
 where d.occurred_at<nullif(current_setting('luminovia.webhook_expiry',true),'')::timestamptz"#,
            "select,delete",
        ),
        (
            "facts",
            r#"select d.id,d.attempts,d.available_at,d.occurred_at,d.state,d.event_type,d.event_id,d.course_id,d.invoice_id,
 d.premium_version,d.academy_release_commit,s.destination,s.integration_version,s.revoked_at subscription_revoked,
 k.organisation_id,k.revoked_at key_revoked,k.expires_at,k.purpose,k.version key_version,o.archived_at organisation_archived,
 s.accounting_issuer,p.active issuer_active,a.email_confirmed_at,
 exists(select from public.user_roles u where u.user_id=p.id and u.role in ('owner','admin')) issuer_staff,
 exists(select from public.user_roles u join public.role_permissions r using(role)
    where u.user_id=p.id and u.role='admin' and r.permission='courses.manage') academy_admin,
 exists(select from public.profiles actor join public.user_roles u on u.user_id=actor.id
    where actor.id=s.accounting_issuer and actor.active and u.role in ('owner','admin')) accounting_staff,
 exists(select from public.user_roles u join public.role_permissions r using(role)
    where u.user_id=s.accounting_issuer and r.permission='finance.gross.read') accounting_read,
 r.id linked_run,r.published,r.archived_at run_archived,v.id linked_invoice,
 i.edition,settings.enabled platform_lms,m.enabled premium_enabled,m.activation,m.version,m.webhook_access_epoch,
 ac.release_commit,l.terms->>'release_commit' licensed_release,l.starts_at,l.expires_at licence_end,l.terms->'modules' modules
 from private.company_course_webhook_deliveries d
 join private.company_course_webhooks s on s.id=d.subscription_id
 join private.company_integration_keys k on k.id=s.integration_id
 join public.organisations o on o.id=k.organisation_id
 join public.profiles p on p.id=k.issued_by
 left join auth.users a on a.id=p.id
 left join public.course_runs r on r.id=d.course_id and r.organisation_id=k.organisation_id
 left join private.accounting_customer_invoices v on v.id=d.invoice_id and v.organisation_id=k.organisation_id
 left join private.company_premium_settings m on m.organisation_id=k.organisation_id
 join private.installation_identity i on i.singleton
 left join private.platform_lms_settings settings using(singleton)
 left join private.academy_course_access ac on ac.installation_id=i.installation_id
 left join private.installation_verified_licence l on l.installation_id=i.installation_id
 where d.state='pending'"#,
            "select",
        ),
        (
            "secret",
            r#"select d.id,s.signing_secret from private.company_course_webhook_deliveries d
 join private.company_course_webhooks s on s.id=d.subscription_id
 where d.state='pending' and d.id=nullif(current_setting('luminovia.webhook_id',true),'')::uuid
 and d.lease_token=nullif(current_setting('luminovia.webhook_lease',true),'')::uuid
 and d.available_at>clock_timestamp()"#,
            "select",
        ),
    ] {
        let join = if name == "queue" { "where" } else { "and" };
        writeln!(
            out,
            r#"create or replace view private.webhook_{name} with(security_barrier=true) as
 {query} {join} ({scope});
 revoke all on private.webhook_{name} from public,anon,authenticated,service_role;
 grant {grants} on private.webhook_{name} to "{login}";"#
        )?;
    }
    super::delivery_events::install(out, login, false)
}
