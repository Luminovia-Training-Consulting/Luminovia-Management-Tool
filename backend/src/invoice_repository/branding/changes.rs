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
    for lock in [
        "select installation_id from private.branding_edit_installation for share",
        "select id from private.branding_edit_actor for share",
        "select role from private.branding_edit_roles order by role for share",
    ] {
        if sqlx::query(lock).fetch_all(&mut *db).await?.is_empty() {
            return Err(DENIED);
        }
    }
    sqlx::query_scalar("select installation_id::text from private.branding_admin")
        .fetch_optional(db)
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
    sqlx::query("insert into private.branding_edit_audit(actor_id,action,details) values(auth.uid(),$1,$2::text::jsonb)").bind(event).bind(detail.to_string()).execute(db).await?;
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
                    .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())) =>
        {
            ()
        }
        _ => return Err(BAD),
    }
    sqlx::query("update private.branding_edit_name set version=$1,name=$2,short_name=$3,theme_color=$4 where version=$5 returning version").bind(version).bind(name).bind(short).bind(&color).bind(p.p_expected_version).fetch_optional(&mut *db).await?.ok_or(STALE)?;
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
    sqlx::query("update private.branding_edit_links set version=$1,support_url=$2,privacy_url=$3,legal_url=$4,terms_url=$5 where version=$6 returning version")
.bind(version).bind(&p.p_support_url).bind(&p.p_privacy_url).bind(&p.p_legal_url).bind(&p.p_terms_url).bind(p.p_expected_version)
.fetch_optional(&mut *db).await?.ok_or(STALE)?;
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
