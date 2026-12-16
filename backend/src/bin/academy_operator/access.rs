use super::*;
fn name(value: &str, limit: usize) -> Result<&str> {
    let size = value.encode_utf16().count();
    require((1..=limit).contains(&size) && value.chars().all(|c|!c.is_control() && !matches!(c,'<'|'>'|'\u{ad}'|'\u{61c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')))?;
    let name = value.trim_matches(' ');
    require(!name.is_empty())?;
    Ok(name)
}
pub(super) async fn pin_brand(db: &mut PgConnection, t: &Terms, b: &Brand) -> Result<()> {
    let name_full = name(&b.name, 72)?;
    let short = name(&b.short_name, 20)?;
    let color = b.theme_color.to_ascii_lowercase();
    require(
        color.len() == 7
            && color.starts_with('#')
            && color.bytes().skip(1).all(|c| c.is_ascii_hexdigit()),
    )?;
    licence::stored_active(db, t).await?;
    let r = access_dao::brand(db, t, name_full, short, &color).await?;
    require(
        r.try_get::<&str, _>("name")? == name_full
            && r.try_get::<&str, _>("short_name")? == short
            && r.try_get::<&str, _>("theme_color")? == color,
    )
}
async fn fences(db: &mut PgConnection) -> Result<()> {
    let relations = access_dao::fences(db).await?;
    for r in relations {
        require(
            r.try_get::<bool, _>("relrowsecurity")?
                && r.try_get::<Option<bool>, _>("polpermissive")? == Some(false)
                && r.try_get::<Option<&str>, _>("polcmd")? == Some("*"),
        )?;
        if r.try_get::<&str, _>("ns")? == "storage" && r.try_get::<&str, _>("name")? == "buckets" {
            require(matches!(
                r.try_get::<Option<&str>, _>("tgenabled")?,
                Some("O" | "A")
            ))?;
        }
    }
    Ok(())
}

pub(super) async fn configure(
    db: &mut PgConnection,
    t: &Terms,
    enabled: bool,
    brand: Option<&Brand>,
) -> Result<Value> {
    if enabled {
        licence::active(t)?;
        if let Some(b) = brand {
            pin_brand(db, t, b).await?;
        }
        fences(db).await?;
        licence::stored_active(db, t).await?;
        // Recheck the signed time window after taking the database locks and
        // immediately before making the release available.
        licence::active(t)?;
    }
    // An expired envelope may close only the exact release it names.
    access_dao::set(db, t, enabled).await?;
    let active = access_dao::release(db, t).await?;
    let current = active.as_deref() == Some(t.release_commit.as_str());
    require(current == enabled)?;
    Ok(
        json!({"installation_id":t.installation_id,"edition":t.edition,"release_commit":t.release_commit,"enabled":current}),
    )
}
