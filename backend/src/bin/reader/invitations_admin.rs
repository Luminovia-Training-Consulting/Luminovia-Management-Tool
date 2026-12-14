//! Signed reservations only. Delivery credentials, claims and completion are
//! intentionally absent. All queries are bound to an actor and request path.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "account_invite_actor",
        r#"select a.id,i.edition,i.enabled,
 current_setting('request.path',true) path,
 nullif(current_setting('luminovia.invite_key',true),'')::uuid request_key,
 nullif(current_setting('luminovia.invite_source',true),'')::uuid source_id,
 nullif(current_setting('luminovia.invite_org',true),'')::uuid org,
 current_setting('luminovia.invite_address',true) address,
 exists(select from private.reader_grants where permission='users.manage') and
 exists(select from private.reader_grants where permission='users.roles.manage') manage,
 exists(select from private.reader_grants where permission='finance.gross.read') finance,
 exists(select from private.reader_grants where permission='courses.manage') courses,
 exists(select from private.reader_grants where permission='organisations.manage') organisations,
 exists(select from private.reader_grants where permission='mail.settings.manage') mail,
 exists(select from private.reader_roles where role='admin') admin,
 exists(select from private.reader_roles where role='management') management,
 exists(select from private.reader_lms_clients where organisation_id=nullif(current_setting('luminovia.invite_org',true),'')::uuid) client
 from private.reader_identity a cross join private.reader_installation i
 where a.operational and i.edition='internal' and current_setting('request.path',true) in
 ('/rpc/reserve_account_creation','/rpc/reserve_participant_account_creation','/rpc/reserve_account_invitation',
 '/rpc/reserve_company_participant_invitation','/rpc/reserve_class_participant_invitation','/rpc/reserve_invitation_delivery_retry')"#,
    ),
    Projection::new(
        "invite_company",
        r#"select * from private.account_invite_actor where enabled and (
 (path='/rpc/reserve_participant_account_creation' and manage and courses)
 or (path='/rpc/reserve_class_participant_invitation' and (courses or client))
 or (path='/rpc/reserve_company_participant_invitation' and (courses or client or organisations))
 or (path='/rpc/reserve_invitation_delivery_retry' and manage and mail and (courses or client)))"#,
    ),
    Projection::new(
        "invite_academy",
        r#"select a.id,a.admin,p.installation_id,
 nullif(current_setting('luminovia.invite_key',true),'')::uuid request_key,
 nullif(current_setting('luminovia.invite_source',true),'')::uuid source_id,
 nullif(current_setting('luminovia.invite_org',true),'')::uuid org,
 current_setting('luminovia.invite_address',true) address
 from private.academy_actor a cross join private.installation_identity p
 where p.singleton and a.administrator and statement_timestamp()<a.expires_at and
 (current_setting('request.path',true)='/rpc/reserve_academy_account' or
 (current_setting('request.path',true)='/rpc/academy_reserve_invitation_delivery_retry' and a.admin
 and exists(select from public.role_permissions where role='admin' and permission='mail.settings.manage')))"#,
    ),
    Projection::new(
        "invite_retry_scope",
        r#"select d.status,d.delivery_class_bound,d.class_id is not null has_class
 from private.company_participant_invitation_dispatches d join private.account_invite_actor a
 on d.invitation_id=a.source_id and d.organisation_id=a.org
 where a.path='/rpc/reserve_invitation_delivery_retry' and a.manage and a.mail"#,
    ),
    Projection::new(
        "invite_address_taken",
        r#"select true taken from auth.users u where lower(u.email) in (
 select address from private.invite_company union all select address from private.invite_academy)
 union all select true from public.invitation_requests r join private.invite_company a on r.email=a.address
 where r.superseded_at is null"#,
    ),
    // Match the worker's one-hour visibility ceiling. The Rust policy
    // checks the distinct rate windows inside this server-enforced scope.
    Projection::new(
        "invite_academy_activity",
        r#"select r.actor_id=a.id own,r.email=a.address destination,
 r.installation_id=a.installation_id local_installation,r.mode,r.status,r.created_at
 from private.academy_account_requests r cross join private.invite_academy a
 where (r.created_at>statement_timestamp()-interval '1 hour' and
 (r.actor_id=a.id or r.installation_id=a.installation_id or r.email=a.address))
 or (r.email=a.address and r.status in ('reserved','cleanup'))"#,
    ),
    Projection::new(
        "invite_previous",
        r#"select r.id,r.status,r.email,r.requested_role,r.organisation_id,r.display_name,
 r.actor_id=a.id own,r.idempotency_key=a.request_key same_key,r.retry_of=a.source_id replacement,r.superseded_at
 from public.invitation_requests r cross join private.account_invite_actor a where a.manage and
 (a.path='/rpc/reserve_account_invitation' or (a.path='/rpc/reserve_invitation_delivery_retry' and a.mail))
 and ((r.actor_id=a.id and r.idempotency_key=a.request_key) or (r.email=a.address and r.superseded_at is null)
 or r.retry_of=a.source_id)"#,
    ),
    Projection::new(
        "invite_recent",
        r#"select r.created_at from public.invitation_requests r join private.account_invite_actor a on a.id=r.actor_id
 where a.manage and r.created_at>now()-interval '15 minutes'"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("invite_lock_","exists(select from private.account_invite_actor) or exists(select from private.invite_academy)",&[
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("company","id","public.organisations","archived_at is null and id in (select org from private.account_invite_actor where manage and finance union all select org from private.invite_company union all select org from private.invite_academy)","select,update(id)")
 ])?;
    c.install("invite_lock_","exists(select from private.invite_company)",&[
 ("platform","enabled","private.platform_lms_settings","singleton and enabled","select,update(enabled)"),
 ("class","id","private.course_classes","organisation_id in(select org from private.invite_company)","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id in(select org from private.invite_company where path='/rpc/reserve_invitation_delivery_retry') and enabled and activation","select,update(organisation_id)"),
 ("dispatch","invitation_id,organisation_id,status,class_id,delivery_class_bound","private.company_participant_invitation_dispatches","(invitation_id,organisation_id) in(select source_id,org from private.invite_company where path='/rpc/reserve_invitation_delivery_retry')","select,update(status)")
 ])?;
    c.install("invite_","exists(select from private.account_invite_actor where manage and path in('/rpc/reserve_account_creation','/rpc/reserve_participant_account_creation'))",&[
 ("creation","id,actor_id,request_id,email,display_name,requested_role,organisation_id,participant_organisation_id,participant_class_id,status,auth_user_id,created_at","private.account_creation_requests","actor_id=auth.uid()","select,insert(actor_id,request_id,email,display_name,requested_role,organisation_id,participant_organisation_id,participant_class_id),update(request_id)")
 ])?;
    c.install("invite_","exists(select from private.invite_company where path<>'/rpc/reserve_participant_account_creation')",&[
 ("dispatch","id,actor_id,request_id,email,display_name,organisation_id,invitation_id,status,class_id,delivery_class_bound,created_at","private.company_participant_invitation_dispatches","actor_id=auth.uid()","select,insert(actor_id,request_id,email,display_name,organisation_id,invitation_id,status,class_id,delivery_class_bound)")
 ])?;
    c.install("invite_","exists(select from private.account_invite_actor where manage and mail and path='/rpc/reserve_invitation_delivery_retry')",&[
 ("source","id,email,display_name,requested_role,organisation_id,superseded_at","public.invitation_requests","id in(select source_id from private.account_invite_actor) and status='failed' and delivery_rejected and auth_user_id is null and requested_role<>'owner'","select,update(superseded_at)")
 ])?;
    c.install("invite_","exists(select from private.account_invite_actor where manage and (path='/rpc/reserve_account_invitation' or (path='/rpc/reserve_invitation_delivery_retry' and mail))) or exists(select from private.invite_company where path<>'/rpc/reserve_participant_account_creation')",&[
 ("reservation","id,actor_id,idempotency_key,email,display_name,requested_role,organisation_id,retry_of","public.invitation_requests","actor_id=auth.uid() and (idempotency_key,email) in(select request_key,address from private.account_invite_actor) and requested_role<>'owner' and (requested_role='participant' and organisation_id in(select org from private.invite_company) or exists(select from private.account_invite_actor where manage and (organisation_id is null or finance)))","select,insert(actor_id,idempotency_key,email,display_name,requested_role,organisation_id,retry_of)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in('invitation.reserved','company.participant_invitation_reserved')","insert")
 ])?;
    c.install("invite_academy_","exists(select from private.invite_academy)",&[
 ("pin","installation_id","private.installation_identity","singleton and edition<>'internal'","select,update(installation_id)"),
 ("seat","revision","private.academy_seat_revision","singleton","select,update(revision)"),
 ("course","id,organisation_id","public.course_runs","archived_at is null and organisation_id in(select org from private.invite_academy where source_id is not null)","select,update(id)"),
 ("requests","id,actor_id,request_id,installation_id,email,display_name,role,organisation_id,mode,company_invitation,status,created_at,user_id,delivery_course_bound,delivery_course_id,retry_of,delivery_rejected","private.academy_account_requests","(actor_id,request_id) in(select id,request_key from private.invite_academy) or id in(select source_id from private.invite_academy) or retry_of in(select source_id from private.invite_academy)","select,update(request_id),insert(actor_id,request_id,installation_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id,retry_of)")
 ])
}
