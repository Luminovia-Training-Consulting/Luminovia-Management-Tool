//! Published assets omit scanner receipts. The command gate is scoped to
//! a trusted file processor with no user JWT and a separate actor binding.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "pwa_manifest",
        r#"select icons.version,b.name,b.short_name,b.theme_color,
 r.name release_name,r.short_name release_short_name,r.theme_color release_theme_color
 from private.installation_identity i join private.installation_verified_licence l using(installation_id)
 left join private.academy_pdf_release_brand r on r.installation_id=i.installation_id and r.release_commit=l.terms->>'release_commit'
 cross join private.academy_public_branding b cross join private.academy_pwa_icon icons
 where i.singleton and i.edition<>'internal' and b.singleton and icons.singleton and icons.icon_192 is not null
 and current_setting('request.path',true)='/rpc/academy_pwa_manifest'"#,
    ),
    Projection::new(
        "pwa_icons",
        r#"select p.version,p.icon_192,p.icon_512,p.maskable_512
 from private.academy_pwa_icon p cross join private.installation_identity i
 where i.singleton and p.singleton and i.edition in ('customer-managed','customer-self-hosted')
 and current_setting('request.path',true)='/rpc/read_academy_pwa_icon'"#,
    ),
    Projection::new(
        "pwa_publisher",
        r#"select p.id,i.installation_id
 from private.installation_identity i join private.installation_verified_licence l using(installation_id)
 join private.academy_course_access a using(installation_id)
 join public.profiles p on p.id=nullif(current_setting('luminovia.pwa_actor',true),'')::uuid and p.active
 join auth.users u on u.id=p.id and u.email_confirmed_at is not null
 where i.singleton and i.edition in ('customer-managed','customer-self-hosted')
 and l.terms->>'release_commit'=a.release_commit and statement_timestamp()>=l.starts_at and statement_timestamp()<l.expires_at
 and exists(select from public.user_roles r join public.role_permissions rp on rp.role=r.role
 where r.user_id=p.id and r.role='admin' and rp.permission='courses.manage')
 and auth.uid() is null and current_setting('request.path',true) in
 ('/service/publish_academy_scanned_logo','/service/publish_academy_scanned_pwa_icon')"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("pwa_publish_","exists(select from private.pwa_publisher)",&[
 ("installation","installation_id","private.installation_identity","singleton and installation_id=(select installation_id from private.pwa_publisher)","select,update(installation_id)"),
 ("actor","id","public.profiles","id=(select id from private.pwa_publisher) and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=(select id from private.pwa_publisher)","select,update(role)"),
 ("logo","version,png,scanner","private.academy_public_logo","singleton and current_setting('request.path',true)='/service/publish_academy_scanned_logo'","select(version),update(version,png,scanner)"),
 ("icons","version,icon_192,icon_512,maskable_512,scanners","private.academy_pwa_icon","singleton and current_setting('request.path',true)='/service/publish_academy_scanned_pwa_icon'","select(version),update(version,icon_192,icon_512,maskable_512,scanners)"),
 ("audit","actor_id,action,details","public.audit_events",r#"actor_id=(select id from private.pwa_publisher) and resource_id is null and
 ((action='academy.logo.changed' and current_setting('request.path',true)='/service/publish_academy_scanned_logo')
 or (action='academy.pwa_icon.changed' and current_setting('request.path',true)='/service/publish_academy_scanned_pwa_icon'))"#,"insert")
 ])
}
