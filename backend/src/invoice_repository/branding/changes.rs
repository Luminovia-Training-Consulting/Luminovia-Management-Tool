use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Name {
    p_expected_version: i32,
    #[serde(deserialize_with = "Option::deserialize")]
    p_name: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    p_short_name: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    p_theme_color: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Links {
    p_expected_version: i32,
    #[serde(deserialize_with = "Option::deserialize")]
    p_support_url: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    p_privacy_url: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    p_legal_url: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    p_terms_url: Option<String>,
}
async fn admin(db: &mut PgConnection) -> Result<String> {
    use crate::invoice_repository::row_dao;
    for lock in [
        row_dao::branding_edit_installation(),
        row_dao::branding_edit_actor(),
        row_dao::branding_edit_roles(),
    ] {
        if lock.all(db).await?.is_empty() {
            return Err(DENIED);
        }
    }
    crate::invoice_repository::projection_dao::branding_admin()
        .scalar_optional(db)
        .await?
        .ok_or(DENIED)
}
fn next(version: i32) -> Result<i32> {
    if version < 0 {
        return Err(BAD);
    }
    version.checked_add(1).ok_or(STALE)
}
async fn audit(db: &mut PgConnection, event: &'static str, detail: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::branding_edit_audit(db, event, &(detail.to_string()))
        .await?;
    Ok(())
}
fn visible(s: &str, limit: usize) -> bool {
    (1..=limit).contains(&s.chars().count())&&!s.chars().any(|c|c.is_control()||matches!(c,'<'|'>'|'\u{ad}'|'\u{61c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
}
pub(super) async fn name(db: &mut PgConnection, p: Name) -> Result<Value> {
    let installation = admin(db).await?;
    let version = next(p.p_expected_version)?;
    let name = p.p_name.as_deref().map(|s| s.trim_matches(' '));
    let short = p.p_short_name.as_deref().map(|s| s.trim_matches(' '));
    let color = p.p_theme_color.as_deref().map(str::to_ascii_lowercase);
    match (name, short, color.as_deref()) {
        (None, None, None) => (),
        (Some(full), Some(brief), Some(hex))
            if visible(full, 72)
                && visible(brief, 20)
                && hex
                    .strip_prefix('#')
                    .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())) => {}
        _ => return Err(BAD),
    }
    crate::invoice_repository::mutation_dao::update_branding_edit_name(
        &mut *db,
        version,
        name,
        short,
        color.as_deref(),
        p.p_expected_version,
    )
    .await?
    .ok_or(STALE)?;
    audit(
        db,
        "academy.branding.changed",
        json!({"version":version,"using_release_defaults":name.is_none()}),
    )
    .await?;
    Ok(
        json!({"installation_id":installation,"version":version,"name":name,"short_name":short,"theme_color":color}),
    )
}
// Public links accept ASCII DNS labels, without credentials or a port.
// The last label starts with a letter. Preserve the submitted URL verbatim.
fn valid_link(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if !rest.is_ascii() || url.len() > 500 {
        return false;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, suffix) = rest.split_at(end);
    let Some((_, last)) = host.rsplit_once('.') else {
        return false;
    };
    last.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        && suffix
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._~:/?#[]@!$&()*+,;=%-".contains(&c))
}
pub(super) async fn links(db: &mut PgConnection, p: Links) -> Result<Value> {
    let installation = admin(db).await?;
    let version = next(p.p_expected_version)?;
    if [
        &p.p_support_url,
        &p.p_privacy_url,
        &p.p_legal_url,
        &p.p_terms_url,
    ]
    .into_iter()
    .flatten()
    .any(|url| !valid_link(url))
    {
        return Err(BAD);
    }
    crate::invoice_repository::mutation_dao::update_branding_edit_links(
        &mut *db,
        version,
        p.p_support_url.as_deref(),
        p.p_privacy_url.as_deref(),
        p.p_legal_url.as_deref(),
        p.p_terms_url.as_deref(),
        p.p_expected_version,
    )
    .await?
    .ok_or(STALE)?;
    audit(
        db,
        "academy.brand_links.changed",
        json!({"version":version}),
    )
    .await?;
    Ok(
        json!({"installation_id":installation,"version":version,"support_url":p.p_support_url,"privacy_url":p.p_privacy_url,"legal_url":p.p_legal_url,"terms_url":p.p_terms_url}),
    )
}
