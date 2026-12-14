//! Public reads expose only published, installation-specific settings.
//! The PWA probe never grants access to the icon or scanner bytes.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "branding_installation",
        r#"select i.installation_id,i.edition from private.installation_identity i
 where i.singleton and current_setting('request.path',true) in
 ('/rpc/academy_public_branding','/rpc/academy_public_brand_links','/rpc/academy_public_logo','/rpc/academy_pwa_icon')
 and (i.edition<>'internal' or auth.uid() is null or exists(select from private.reader_identity where operational))"#,
    ),
    Projection::new(
        "branding_name",
        r#"select i.installation_id,b.version,b.name,b.short_name,b.theme_color
 from private.branding_installation i cross join private.academy_public_branding b
 where b.singleton and i.edition<>'internal' and current_setting('request.path',true)='/rpc/academy_public_branding'"#,
    ),
    Projection::new(
        "branding_links",
        r#"select i.installation_id,b.version,b.support_url,b.privacy_url,b.legal_url,b.terms_url
 from private.branding_installation i cross join private.academy_public_brand_links b
 where b.singleton and i.edition<>'internal' and current_setting('request.path',true)='/rpc/academy_public_brand_links'"#,
    ),
    Projection::new(
        "branding_logo",
        r#"select i.installation_id,b.version,b.png
 from private.branding_installation i cross join private.academy_public_logo b
 where b.singleton and i.edition in ('customer-managed','customer-self-hosted')
 and current_setting('request.path',true)='/rpc/academy_public_logo'"#,
    ),
    Projection::new(
        "branding_icon",
        r#"select i.installation_id,b.version,b.icon_192 is not null as custom
 from private.branding_installation i cross join private.academy_pwa_icon b
 where b.singleton and i.edition in ('customer-managed','customer-self-hosted')
 and current_setting('request.path',true)='/rpc/academy_pwa_icon'"#,
    ),
    Projection::new(
        "branding_admin",
        r#"select a.id,i.installation_id from private.academy_actor a
 cross join private.installation_identity i where i.singleton and a.admin and a.operational
 and statement_timestamp()<a.expires_at and current_setting('request.path',true) in
 ('/rpc/save_academy_public_branding','/rpc/save_academy_public_brand_links')"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("branding_edit_","exists(select from private.branding_admin)",&[
("installation","installation_id","private.installation_identity","singleton and edition<>'internal'","select,update(installation_id)"),
("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
("name","version,name,short_name,theme_color","private.academy_public_branding","singleton and current_setting('request.path',true)='/rpc/save_academy_public_branding'","select,update(version,name,short_name,theme_color)"),
("links","version,support_url,privacy_url,legal_url,terms_url","private.academy_public_brand_links","singleton and current_setting('request.path',true)='/rpc/save_academy_public_brand_links'","select,update(version,support_url,privacy_url,legal_url,terms_url)"),
("audit","actor_id,action,details","public.audit_events",r#"actor_id=auth.uid() and resource_id is null and (
 (current_setting('request.path',true)='/rpc/save_academy_public_branding' and action='academy.branding.changed') or
 (current_setting('request.path',true)='/rpc/save_academy_public_brand_links' and action='academy.brand_links.changed'))"#,"insert")
])
}
