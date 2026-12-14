use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_id: Value,
    p_title: String,
    p_locale: String,
    p_category_id: String,
    p_content: Value,
    p_status: String,
    p_expected_version: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attach {
    p_page_id: String,
    p_revision: i32,
    p_version_id: String,
    p_remove: bool,
}

async fn check_rate(db: &mut PgConnection) -> Result<()> {
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('knowledge-author:'||auth.uid()::text,0))",
    )
    .execute(&mut *db)
    .await?;
    let recent = sqlx::query_as::<_, (String, String)>(
        "select created_at::text,clock_timestamp()::text from private.wiki_author_revisions r
 where created_at is not null order by r.created_at desc limit 20",
    )
    .fetch_all(db)
    .await?;
    if let Some((at, now)) = recent.get(19) {
        use crate::invoice_repository::period::stamp;
        let cutoff = stamp(now)?
            .checked_sub(jiff::SignedDuration::from_secs(60))
            .map_err(|_| INVALID)?;
        if stamp(at)? > cutoff {
            return Err(ReadError::TooLarge);
        }
    }
    Ok(())
}

async fn head(
    db: &mut PgConnection,
    page: Option<String>,
    expected: Option<i32>,
) -> Result<(String, i32, Option<i32>)> {
    if let Some(key) = page {
        context(db, &key, None, None).await?;
        let (current, published): (i32, Option<i32>) = sqlx::query_as(
            "select current_version,published_version from private.wiki_author_page for update",
        )
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
        if expected != Some(current) {
            return Err(STALE);
        }
        return Ok((key, current.checked_add(1).ok_or(STALE)?, published));
    }
    if expected.is_some() {
        return Err(BAD);
    }
    let key: String = sqlx::query_scalar("select gen_random_uuid()::text")
        .fetch_one(&mut *db)
        .await?;
    context(db, &key, None, None).await?;
    sqlx::query("insert into private.wiki_author_create(id,owner_id,current_version) values($1::text::uuid,auth.uid(),1)").bind(&key).execute(db).await?;
    Ok((key, 1, None))
}

pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let manager: bool = sqlx::query_scalar("select wiki from private.wiki_reader_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let title = p.p_title.trim_matches(' ');
    if !(1..=200).contains(&title.chars().count())
        || title.contains('\0')
        || !matches!(p.p_locale.as_str(), "de" | "en")
        || !matches!(p.p_status.as_str(), "draft" | "published" | "archived")
    {
        return Err(BAD);
    }
    let published = p.p_status == "published";
    let archived = p.p_status == "archived";
    if (published || archived) && !manager {
        return Err(DENIED);
    }
    let category = id(&p.p_category_id)?;
    sqlx::query("select id from private.wiki_author_category where id=$1::text::uuid for share")
        .bind(&category)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let text = plain(&p.p_content)?;
    if text.contains('\0') || published && text.trim_matches(' ').is_empty() {
        return Err(BAD);
    }
    let wire = p.p_content.to_string();
    if wire.len() > 200_000 {
        return Err(BAD);
    }
    let source: String = sqlx::query_scalar("select $1::text::jsonb::text")
        .bind(wire)
        .fetch_one(&mut *db)
        .await?;
    if source.len() > 200_000 {
        return Err(BAD);
    }
    check_rate(db).await?;
    let (key, next, previous) = head(db, optional(p.p_id)?, p.p_expected_version).await?;
    sqlx::query("select set_config('luminovia.wiki_revision_effect','rust-v1',true),
     set_config('luminovia.wiki_effect_version',$1,true),set_config('luminovia.wiki_effect_previous',$2,true)")
        .bind(next.to_string()).bind((next - 1).to_string()).execute(&mut *db).await?;
    sqlx::query("insert into private.wiki_author_revision(page_id,version,title,locale,category_id,content,content_text,editor_id,published) values($1::text::uuid,$2,$3,$4,$5::text::uuid,$6::text::jsonb,$7,auth.uid(),$8)")
 .bind(&key).bind(next).bind(title).bind(p.p_locale).bind(category).bind(source).bind(text).bind(published).execute(&mut *db).await?;
    if next > 1 {
        copy_revision_links(db, next).await?;
    }
    let published_version = if published { Some(next) } else { previous };
    let updated=sqlx::query("update private.wiki_author_page set current_version=$1,published_version=$2,archived=$3,updated_at=clock_timestamp() where id=$4::text::uuid")
 .bind(next).bind(published_version).bind(archived).bind(&key).execute(&mut *db).await?;
    if updated.rows_affected() != 1 {
        return Err(STALE);
    }
    let details = json!({"version":next,"published":published,"archived":archived});
    sqlx::query("insert into private.wiki_author_audit(actor_id,action,resource_id,details) values(auth.uid(),'wiki.revision_saved',$1::text::uuid,$2::text::jsonb)").bind(&key).bind(details.to_string()).execute(db).await?;
    Ok(json!({"page_id":key,"version":next,"published_version":published_version}))
}

async fn copy_revision_links(db: &mut PgConnection, next: i32) -> Result<()> {
    // The page stays locked until both copies and the head change commit.
    // Prior attachment attribution is intentionally retained.
    sqlx::query(
        "insert into private.learning_effect_wiki_attachments(page_id,revision,version_id,added_by)
     select page_id,$1,version_id,added_by from private.learning_effect_previous_attachments
     on conflict do nothing",
    )
    .bind(next)
    .execute(&mut *db)
    .await?;
    sqlx::query(
        "insert into private.learning_effect_wiki_templates(page_id,revision,template_id)
     select page_id,$1,template_id from private.learning_effect_previous_templates
     on conflict do nothing",
    )
    .bind(next)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn attach(db: &mut PgConnection, p: Attach) -> Result<Value> {
    let page = id(&p.p_page_id)?;
    let version = id(&p.p_version_id)?;
    context(db, &page, None, Some(&version)).await?;
    let (current, published): (i32, Option<i32>) = sqlx::query_as(
        "select current_version,published_version from private.wiki_edit_page for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if current != p.p_revision || Some(current) == published {
        return Err(STALE);
    }
    if p.p_remove {
        sqlx::query("delete from private.wiki_edit_links where version_id=$1::text::uuid")
            .bind(version)
            .execute(db)
            .await?;
        return Ok(Value::Null);
    }
    sqlx::query("select id from private.wiki_edit_document for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.wiki_edit_versions for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    // Put the requested version first even if a legacy page exceeds the limit.
    let links=sqlx::query_scalar::<_,String>("select version_id::text from private.wiki_edit_links order by (version_id=$1::text::uuid) desc nulls last limit 20")
        .bind(&version).fetch_all(&mut *db).await?;
    if !links.contains(&version) {
        if links.len() >= 20 {
            return Err(ReadError::TooLarge);
        }
        sqlx::query("insert into private.wiki_edit_attach(page_id,revision,version_id,added_by) values($1::text::uuid,$2,$3::text::uuid,auth.uid()) on conflict do nothing")
 .bind(page).bind(current).bind(version).execute(db).await?;
    }
    Ok(Value::Null)
}
