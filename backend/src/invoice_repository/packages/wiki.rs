use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reference {
    p_page_id: String,
    p_revision: i32,
    p_template_id: String,
    p_remove: bool,
    p_organisation_id: Option<String>,
}
pub(super) async fn reference(db: &mut PgConnection, p: Reference) -> Result<Value> {
    let page = id(&p.p_page_id)?;
    let template = id(&p.p_template_id)?;
    let org = p.p_organisation_id.as_deref().map(id).transpose()?;
    sqlx::query("select set_config('luminovia.wiki_target',$1,true),set_config('luminovia.wiki_template',$2,true)").bind(&page).bind(&template).execute(&mut *db).await?;
    if let Some(company) = &org {
        sqlx::query("select id from private.package_wiki_profile for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select user_id from private.package_wiki_roles for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select organisation_id from private.package_wiki_members where organisation_id=$1::text::uuid for share").bind(company).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        sqlx::query(
            "select id from private.package_wiki_companies where id=$1::text::uuid for share",
        )
        .bind(company)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    }
    let (current, published): (i32, Option<i32>) = sqlx::query_as(
        "select current_version,published_version from private.package_wiki_pages for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if current != p.p_revision || Some(current) == published {
        return Err(CONFLICT);
    }
    sqlx::query(
        "select id from private.package_wiki_templates where $1 or archived_at is null for share",
    )
    .bind(p.p_remove)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let r=sqlx::query("select owner_organisation_id::text,courses,client,building_block,company_run,owned,exclusive_client,current_teacher,learner from private.package_wiki_scope").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let owner = r.try_get::<Option<&str>, _>(0)?;
    let allowed = if let Some(company) = org.as_deref() {
        owner == Some(company)
    } else {
        let courses = r.try_get::<bool, _>(1)?;
        let client = r.try_get::<bool, _>(2)?;
        let global = owner.is_none() && (r.try_get::<bool, _>(3)? || !r.try_get::<bool, _>(4)?);
        let readable = r.try_get::<bool, _>(5)?
            || r.try_get::<bool, _>(6)?
            || r.try_get::<bool, _>(7)?
            || (!client && r.try_get::<bool, _>(8)?);
        courses || readable && (!client || global)
    };
    if !allowed {
        return Err(DENIED);
    }
    if p.p_remove {
        sqlx::query("delete from private.package_wiki_links where page_id=$1::text::uuid and revision=$2 and template_id=$3::text::uuid").bind(page).bind(current).bind(template).execute(db).await?;
    } else {
        use crate::invoice_repository::wiki::{LINK_LIMIT, needs_link};
        // Keep the idempotent target in the bounded snapshot without asking
        // PostgreSQL to compute a priority boolean sort. Rust decides whether
        // it was already linked and applies the cap to the remaining rows.
        let links: Vec<String> = sqlx::query_scalar(
            "(select template_id::text from private.package_wiki_links
              where revision=$2 and template_id=$1::text::uuid limit 1)
             union all
             (select template_id::text from private.package_wiki_links
              where revision=$2 and template_id<>$1::text::uuid limit $3)",
        )
        .bind(&template)
        .bind(current)
        .bind(LINK_LIMIT)
        .fetch_all(&mut *db)
        .await?;
        if needs_link(&links, &template)? {
            sqlx::query("insert into private.package_wiki_links(page_id,revision,template_id) values($1::text::uuid,$2,$3::text::uuid)").bind(page).bind(current).bind(template).execute(db).await?;
        }
    }
    Ok(Value::Null)
}
