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
    sqlx::query("insert into private.academy_pdf_release_brand(installation_id,release_commit,name,short_name,theme_color) values($1::text::uuid,$2,$3,$4,$5) on conflict (installation_id,release_commit) do nothing")
 .bind(&t.installation_id).bind(&t.release_commit).bind(name_full).bind(short).bind(&color).execute(&mut *db).await?;
    let r=sqlx::query("select name,short_name,theme_color from private.academy_pdf_release_brand where installation_id=$1::text::uuid and release_commit=$2 for share")
 .bind(&t.installation_id).bind(&t.release_commit).fetch_one(db).await?;
    require(
        r.try_get::<&str, _>("name")? == name_full
            && r.try_get::<&str, _>("short_name")? == short
            && r.try_get::<&str, _>("theme_color")? == color,
    )
}
async fn fences(db: &mut PgConnection) -> Result<()> {
    let relations=sqlx::query("select n.nspname::text as ns,c.relname::text as name,c.relrowsecurity,
 p.polpermissive,p.polcmd::text,t.tgenabled::text
 from pg_catalog.pg_class c join pg_catalog.pg_namespace n on n.oid=c.relnamespace
 left join pg_catalog.pg_policy p on p.polrelid=c.oid and p.polname='portal_internal_transport'
 left join pg_catalog.pg_trigger t on t.tgrelid=c.oid and t.tgname='keep_installation_storage_private'
 where (n.nspname='public' and c.relname in ('messages','message_reactions','chat_members','course_chat_activity'))
 or (n.nspname='realtime' and c.relname='messages') or (n.nspname='storage' and c.relname in ('buckets','objects'))")
 .fetch_all(db).await?;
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
        sqlx::query("insert into private.academy_course_access(installation_id,release_commit) values($1::text::uuid,$2)
 on conflict (installation_id) do update set release_commit=excluded.release_commit")
 .bind(&t.installation_id).bind(&t.release_commit).execute(&mut *db).await?;
    } else {
        // An expired envelope may close only the exact release it names.
        sqlx::query("delete from private.academy_course_access where installation_id=$1::text::uuid and release_commit=$2")
 .bind(&t.installation_id).bind(&t.release_commit).execute(&mut *db).await?;
    }
    let active:Option<String>=sqlx::query_scalar("select release_commit from private.academy_course_access where installation_id=$1::text::uuid")
 .bind(&t.installation_id).fetch_optional(db).await?;
    let current = active.as_deref() == Some(t.release_commit.as_str());
    require(current == enabled)?;
    Ok(
        json!({"installation_id":t.installation_id,"edition":t.edition,"release_commit":t.release_commit,"enabled":current}),
    )
}
