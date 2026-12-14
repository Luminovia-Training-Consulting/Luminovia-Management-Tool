//! The directory exposes only the identity columns used by account management.
//! Membership changes and role reviews use a single transaction-local target.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "staff_accounts_actor",
        r#"select c.id,c.target,c.users,c.roles,c.admin,c.management,c.owner,c.courses,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer','client','guest','participant')) ordinary,
 (c.roles and c.companies or exists(select from private.reader_grants where permission='finance.gross.read')) memberships
 from private.catalogue_actor c where current_setting('request.path',true) in
 ('/rpc/account_users','/rpc/account_role_catalog','/rpc/set_account_roles','/rpc/set_account_roles_with_organisation','/rpc/set_roles_with_participant_company','/rpc/manage_client_organisation')"#,
    ),
    Projection::new(
        "staff_accounts_permissions",
        r#"select role,permission from public.role_permissions
 where current_setting('request.path',true)='/rpc/account_role_catalog' and (select users from private.staff_accounts_actor)
 and role in ('admin','client','guest','lecturer','management','participant','senior_lecturer')"#,
    ),
    Projection::new(
        "staff_accounts_people",
        r#"select p.id,p.luminovia_user_id,p.display_name,p.active,p.locale,p.time_zone,p.created_at,u.email
 from public.profiles p join auth.users u on u.id=p.id
 where current_setting('request.path',true)='/rpc/account_users' and (select users from private.staff_accounts_actor)"#,
    ),
    Projection::new(
        "staff_accounts_roles",
        r#"select r.user_id,r.role from public.user_roles r join private.staff_accounts_actor a
 on ((current_setting('request.path',true)='/rpc/account_users' and a.users)
 or (r.user_id=a.target and (a.roles or a.memberships and a.id=a.target and (a.admin or a.owner))))"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("staff_accounts_",
 r#"current_setting('request.path',true)='/rpc/manage_client_organisation'
 and exists(select from private.staff_accounts_actor a where a.memberships and
 ((a.target=a.id and (a.admin or a.owner)) or (a.target<>a.id and a.roles and (a.admin or
 (a.management and not exists(select from public.user_roles r where r.user_id=a.target and r.role in ('admin','management')))
 or (a.ordinary and not exists(select from public.user_roles r where r.user_id=a.target and r.role in ('admin','management','lecturer','senior_lecturer','client','guest','participant')))))))"#,&[
 ("target","id,active","public.profiles","id=(select target from private.staff_accounts_actor)","select,update(id)"),
 ("company","id,archived_at","public.organisations","id=nullif(current_setting('luminovia.staff_company',true),'')::uuid","select,update(id)"),
 ("memberships","user_id,organisation_id,removed_at","public.client_organisation_memberships",
 "user_id=(select target from private.staff_accounts_actor) and organisation_id in(select id from private.staff_accounts_company)","select,insert,update(removed_at)"),
 ("audit","actor_id,resource_id,action,details","public.audit_events",
 "actor_id=auth.uid() and action in ('client.membership_added','client.membership_removed') and resource_id=(select target from private.staff_accounts_actor)","insert")
 ])
}
