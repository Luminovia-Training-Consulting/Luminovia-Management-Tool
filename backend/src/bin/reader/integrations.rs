//! Human administration only. No delivery payloads, worker leases, key
//! hashes or signing secrets are selected by these projections.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "integration_authorities",
        r#"select p.id,
 exists(select from public.user_roles where user_id=p.id and role in ('admin','owner')) internal_admin,
 exists(select from public.user_roles where user_id=p.id and role='admin') premium_admin,
 exists(select from public.user_roles r join public.role_permissions g on g.role=r.role
 where r.user_id=p.id and g.permission='finance.gross.read') gross,
 exists(select from public.user_roles r join public.role_permissions g on g.role=r.role
 where r.user_id=p.id and r.role='management' and g.permission='organisations.manage') management,
 exists(select from public.user_roles r join public.role_permissions g on g.role=r.role
 join auth.users u on u.id=r.user_id and u.email_confirmed_at is not null
 where r.user_id=p.id and r.role='admin' and g.permission='courses.manage') academy_admin
 from public.profiles p where p.active"#,
    ),
    Projection::new(
        "integration_actor",
        r#"select a.id,i.edition='internal' internal,i.installed_release,
 case when i.edition='internal' then a.internal_admin else a.academy_admin end administrator,
 i.edition='internal' and a.internal_admin and a.gross accounting,
 i.edition='internal' and a.premium_admin premium_admin,
 i.edition='internal' and a.management management,
 nullif(current_setting('luminovia.integration_company',true),'')::uuid company,
 nullif(current_setting('luminovia.integration_key',true),'')::uuid target_key,
 nullif(current_setting('luminovia.integration_subscription',true),'')::uuid subscription
 from private.reader_identity viewer join private.integration_authorities a on a.id=viewer.id cross join private.reader_installation i
 where viewer.operational and current_user='authenticated' and auth.jwt()->>'role'='authenticated'
 and current_setting('request.method',true)='POST' and current_setting('request.path',true) in (
 '/rpc/company_integration_keys','/rpc/issue_company_integration_key','/rpc/issue_scoped_company_integration_key','/rpc/revoke_company_integration_key',
 '/rpc/company_course_webhook_list','/rpc/company_course_webhook_subscribe','/rpc/company_accounting_webhook_subscribe',
 '/rpc/company_course_webhook_revoke','/rpc/academy_subscribe_course_webhook','/rpc/academy_revoke_course_webhook')
 and (i.edition='internal' or (a.academy_admin and i.licensed_release=i.installed_release and
 statement_timestamp()>=i.starts_at and statement_timestamp()<i.expires_at))"#,
    ),
    Projection::new(
        "integration_company",
        r#"select a.*,o.archived_at,i.enabled platform,p.enabled,p.activation,p.webhook_access_epoch,p.version
 from private.integration_actor a join public.organisations o on o.id=a.company cross join private.reader_installation i
 left join private.company_premium_settings p on p.organisation_id=o.id
 where a.administrator or a.management or (a.internal and exists(select from private.dashboard_memberships m where m.organisation_id=o.id))"#,
    ),
    Projection::new(
        "integration_target",
        r#"select k.organisation_id from private.company_integration_keys k join private.integration_actor a on a.target_key=k.id
 where current_setting('request.path',true)='/rpc/revoke_company_integration_key' and k.purpose<>'academy-webhook' and
 (a.administrator or a.management or (a.internal and exists(select from private.dashboard_memberships m where m.organisation_id=k.organisation_id)))"#,
    ),
    Projection::new(
        "integration_key_facts",
        r#"select k.id,k.label,k.created_at,k.expires_at,k.revoked_at,k.version,k.last_used_at,k.purpose,
 case when a.internal then issuer.internal_admin else issuer.academy_admin end issuer_authorized
 from private.integration_company a join private.company_integration_keys k on k.organisation_id=a.company
 left join private.integration_authorities issuer on issuer.id=k.issued_by"#,
    ),
    Projection::new(
        "integration_keys",
        r#"select k.id,k.label,k.created_at,k.expires_at,k.revoked_at,k.version,k.last_used_at,k.purpose,
 case when a.internal and a.administrator then k.issuer_authorized end issuer_authorized
 from private.integration_key_facts k cross join private.integration_company a where k.purpose<>'academy-webhook'"#,
    ),
    Projection::new(
        "integration_hook_facts",
        r#"select s.id,s.integration_id,s.integration_version,s.destination,s.created_at,s.premium_events,
 s.revoked_at is not null revoked,s.accounting_issuer is not null accounting_events,
 issuer.internal_admin and issuer.gross accounting_authorized,k.label,k.purpose,k.version,k.expires_at,k.issuer_authorized,
 k.revoked_at is not null key_revoked from private.integration_key_facts k join private.company_course_webhooks s on s.integration_id=k.id
 left join private.integration_authorities issuer on issuer.id=s.accounting_issuer where (select administrator from private.integration_company)"#,
    ),
    Projection::new(
        "integration_hooks",
        r#"select h.* from private.integration_hook_facts h
 where not h.accounting_events or (select accounting from private.integration_company)"#,
    ),
    Projection::new(
        "integration_deliveries",
        r#"select d.subscription_id,d.id,d.event_id,d.event_type,d.occurred_at,d.attempts,d.state,d.available_at,
 d.premium_version,d.academy_release_commit from private.company_course_webhook_deliveries d
 join private.integration_hooks h on h.id=d.subscription_id where current_setting('request.path',true)='/rpc/company_course_webhook_list'"#,
    ),
    Projection::new(
        "integration_candidates",
        r#"select k.id,k.version,k.purpose,k.issuer_authorized,k.revoked_at is not null revoked,k.expires_at
 from private.integration_key_facts k join private.integration_company a on k.id=a.target_key where a.administrator"#,
    ),
    // Hidden accounting destinations participate in uniqueness and capacity
    // checks. Only the exact submitted alias can be compared.
    Projection::new(
        "integration_capacity",
        r#"select h.integration_id=(select target_key from private.integration_actor) same_key,
 h.destination=current_setting('luminovia.integration_alias',true) same_alias,h.integration_version,h.revoked,h.accounting_events,
 h.accounting_authorized,h.purpose,h.version,h.expires_at,h.issuer_authorized,h.key_revoked
 from private.integration_hook_facts h where current_setting('request.path',true) in
 ('/rpc/company_course_webhook_subscribe','/rpc/company_accounting_webhook_subscribe','/rpc/academy_subscribe_course_webhook')"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("integration_lock_","exists(select from private.integration_company)",&[
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("academy","singleton","private.installation_identity","singleton and edition<>'internal' and (select administrator from private.integration_company)","select,update(singleton)"),
 ("company","id","public.organisations","id=(select company from private.integration_company)","select,update(id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and ((action in('integration.created','integration.rotated','integration.revoked') and resource_id in(select id from private.integration_keys)) or (action in('integration.webhook_created','integration.webhook_revoked') and resource_id in(select id from private.integration_hooks)))","insert")
 ])?;
    c.install("integration_manage_","exists(select from private.integration_company where archived_at is null) and current_setting('request.path',true) in ('/rpc/issue_company_integration_key','/rpc/issue_scoped_company_integration_key')",&[
 ("create","id,organisation_id,label,secret_hash,issued_by,expires_at,purpose,version","private.company_integration_keys","organisation_id=(select company from private.integration_company) and issued_by=auth.uid() and purpose in ('course-index','course-enrolment','course-report')","select(id,version),insert(organisation_id,label,secret_hash,issued_by,expires_at,purpose)"),
 ("rotate","id,version,revoked_at,purpose,label,secret_hash,issued_by,expires_at,window_requests,window_started_at","private.company_integration_keys","(organisation_id,id)=(select company,target_key from private.integration_company) and purpose<>'academy-webhook'","select(id,version,revoked_at,purpose),update(label,secret_hash,issued_by,expires_at,version,window_requests,window_started_at)")
 ])?;
    c.install("integration_revoke_","current_setting('request.path',true)='/rpc/revoke_company_integration_key'",&[
 ("key","id,version,revoked_at","private.company_integration_keys","(organisation_id,id)=(select company,target_key from private.integration_company) and purpose<>'academy-webhook'","select,update(version,revoked_at)")
 ])?;
    c.install("integration_academy_","exists(select from private.integration_company where administrator and not internal)",&[
 ("create","id,organisation_id,label,secret_hash,issued_by,expires_at,purpose","private.company_integration_keys","current_setting('request.path',true)='/rpc/academy_subscribe_course_webhook' and organisation_id=(select company from private.integration_company where archived_at is null) and issued_by=auth.uid() and purpose='academy-webhook'","select(id),insert(organisation_id,label,secret_hash,issued_by,expires_at,purpose)"),
 ("revoke","id,version,revoked_at","private.company_integration_keys","current_setting('request.path',true)='/rpc/academy_revoke_course_webhook' and purpose='academy-webhook' and (organisation_id,id)=(select company,target_key from private.integration_company)","select,update(version,revoked_at)")
 ])?;
    c.install("integration_subscribe_","exists(select from private.integration_company where administrator and archived_at is null and ((not internal and current_setting('request.path',true)='/rpc/academy_subscribe_course_webhook') or (internal and current_setting('request.path',true)='/rpc/company_course_webhook_subscribe') or (accounting and current_setting('request.path',true)='/rpc/company_accounting_webhook_subscribe')))",&[
 ("key","id","private.company_integration_keys","(organisation_id,id)=(select company,target_key from private.integration_company)","select,update(id)"),
 ("hook","id,integration_id,integration_version,destination,premium_events,signing_secret,accounting_issuer","private.company_course_webhooks","(integration_id,integration_version) in(select id,version from private.integration_candidates where issuer_authorized and not revoked and expires_at>statement_timestamp() and purpose=case when (select internal from private.integration_company) then 'course-index' else 'academy-webhook' end) and (not premium_events or (select not internal or (premium_admin and platform and enabled and activation) from private.integration_company)) and destination=current_setting('luminovia.integration_alias',true) and ((accounting_issuer is null and current_setting('request.path',true)<>'/rpc/company_accounting_webhook_subscribe') or (accounting_issuer=auth.uid() and current_setting('request.path',true)='/rpc/company_accounting_webhook_subscribe' and (select accounting from private.integration_company)))","select(id),insert(integration_id,integration_version,destination,premium_events,signing_secret,accounting_issuer)")
 ])?;
    c.install("integration_cancel_","exists(select from private.integration_company where administrator and ((internal and current_setting('request.path',true)='/rpc/company_course_webhook_revoke') or (not internal and current_setting('request.path',true)='/rpc/academy_revoke_course_webhook')))",&[
 ("hook","id,revoked_at","private.company_course_webhooks","id=(select subscription from private.integration_company) and id in(select id from private.integration_hooks)","select,update(revoked_at)"),
 ("deliveries","subscription_id,state,lease_token","private.company_course_webhook_deliveries","subscription_id in(select id from private.integration_cancel_hook where revoked_at is not null)","select(subscription_id,state),update(state,lease_token)")
 ])
}
