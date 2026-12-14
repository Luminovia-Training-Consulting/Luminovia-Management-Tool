//! Login is the only point that needs to distinguish an unfinished password
//! or authenticator challenge from an inactive account. These views never
//! expose a factor identifier, JWT, licence text or release identifier.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "portal_sign_in",
        r#"select auth.uid() id,
 exists(select from private.account_password_setup pw where pw.user_id=auth.uid()) password_pending,
 a.id is not null admitted,a.operational,a.participant,a.guest,
 exists(select from public.profiles p join public.user_roles u on u.user_id=p.id
        where p.id=auth.uid() and p.active and u.role in ('owner','admin')) privileged
 from private.privileged_authenticator_policy policy left join private.reader_identity a on a.id=auth.uid()
 where policy.singleton and auth.uid() is not null"#,
    ),
    Projection::new(
        "portal_installation",
        r#"select i.installation_id,i.edition,s.enabled is true enabled,
 l.installation_id is not null licensed,l.starts_at,l.expires_at,l.grace_until,
 statement_timestamp() observed,
 coalesce(a.release_commit=l.terms->>'release_commit',false) matching_release,
 coalesce(l.terms->'modules'='["lms-standard"]'::jsonb,false) standard_modules
 from private.installation_identity i left join private.platform_lms_settings s using(singleton)
 left join private.installation_verified_licence l using(installation_id)
 left join private.academy_course_access a using(installation_id)
 where i.singleton and (current_setting('request.path',true)='/rpc/installation_capabilities'
 or (auth.uid() is not null and current_setting('request.path',true) in ('/rpc/portal_access','/rpc/get_my_permissions')))"#,
    ),
];

pub(super) fn commands(_c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    Ok(())
}
