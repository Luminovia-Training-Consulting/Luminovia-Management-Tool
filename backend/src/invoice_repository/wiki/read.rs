use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct List {
    p_search: Option<String>,
    p_locale: Option<String>,
    p_category_id: Option<String>,
    p_include_archived: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Links {
    p_page_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Templates {
    p_page_id: String,
    p_organisation_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Choices {
    p_page_id: String,
    p_organisation_id: Value,
}

fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn array(rows: Vec<String>) -> Result<Value> {
    Ok(Value::Array(
        rows.into_iter()
            .map(|s| parse(&s))
            .collect::<Result<Vec<_>>>()?,
    ))
}
fn summary(raw: &str) -> Result<Value> {
    let mut data = parse(raw)?;
    let fields = data.as_object_mut().ok_or(INVALID)?;
    let editor = fields
        .remove("editor")
        .and_then(|v| v.as_bool())
        .ok_or(INVALID)?;
    let archived = fields
        .remove("archived")
        .and_then(|v| v.as_bool())
        .ok_or(INVALID)?;
    let status = if archived {
        "archived"
    } else if data["published_version"].is_null() {
        "draft"
    } else {
        "published"
    };
    data["status"] = json!(status);
    data["has_draft"] = json!(editor && data["version"] != data["published_version"]);
    Ok(data)
}
async fn visible(db: &mut PgConnection, page: &str, org: Option<&str>) -> Result<()> {
    context(db, &id(page)?, org, None).await?;
    sqlx::query("select id from private.wiki_reader_pages where org_key is null or org_key in(select organisation_id from private.dashboard_memberships)").fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    let category = p.p_category_id.as_deref().map(id).transpose()?;
    let search = p.p_search.unwrap_or_default();
    let locale = p.p_locale.unwrap_or_default();
    if search.contains('\0') || locale.contains('\0') {
        return Err(BAD);
    }
    let rows=sqlx::query_scalar::<_,String>("select row_to_json(item)::text from
 (select id,title,locale,category_id,category_label_de,category_label_en,owner_id,owner_name,archived,editor,version,published_version,updated_at
 from private.wiki_reader_current where (not archived or $1) and ($2::text is null or category_id=$2::text::uuid)
 and ($3::text='' or locale=$3) and ($4::text='' or strpos(lower(title||' '||content_text),lower($4))>0)
 order by updated_at desc,id limit 200) item order by item.updated_at desc,item.id")
 .bind(p.p_include_archived.unwrap_or_default()).bind(category).bind(locale).bind(search).fetch_all(db).await?;
    Ok(Value::Array(
        rows.iter()
            .map(|r| summary(r))
            .collect::<Result<Vec<_>>>()?,
    ))
}
pub(super) async fn page(db: &mut PgConnection, p: Key) -> Result<Value> {
    visible(db, &p.p_id, None).await?;
    let raw:String=sqlx::query_scalar("select row_to_json(item)::text from (select id,title,locale,category_id,category_label_de,category_label_en,owner_id,owner_name,archived,editor,version,published_version,updated_at,content from private.wiki_reader_current) item").fetch_optional(db).await?.ok_or(DENIED)?;
    summary(&raw)
}
pub(super) async fn history(db: &mut PgConnection, p: Key) -> Result<Value> {
    visible(db, &p.p_id, None).await?;
    array(sqlx::query_scalar("select row_to_json(h)::text from private.wiki_reader_history h order by h.version desc").fetch_all(db).await?)
}
pub(super) async fn attachments(db: &mut PgConnection, p: Links) -> Result<Value> {
    visible(db, &p.p_page_id, None).await?;
    array(sqlx::query_scalar("select row_to_json(x)::text from (select id,version_id,name from private.wiki_reader_attachments) x order by name,id").fetch_all(db).await?)
}
pub(super) async fn access(db: &mut PgConnection, p: Key) -> Result<Value> {
    sqlx::query("select set_config('luminovia.wiki_link',$1,true)")
        .bind(id(&p.p_id)?)
        .execute(&mut *db)
        .await?;
    let raw: String =
        sqlx::query_scalar("select row_to_json(a)::text from private.wiki_reader_attachments a")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    parse(&raw)
}
pub(super) async fn templates(db: &mut PgConnection, p: Templates) -> Result<Value> {
    let org = p.p_organisation_id.as_deref().map(id).transpose()?;
    visible(db, &p.p_page_id, org.as_deref()).await?;
    array(sqlx::query_scalar("select row_to_json(t)::text from (select id template_id,title,archived from private.wiki_reader_templates) t order by title,template_id").fetch_all(db).await?)
}
pub(super) async fn choices(db: &mut PgConnection, p: Choices) -> Result<Value> {
    let org = optional(p.p_organisation_id)?;
    context(db, &id(&p.p_page_id)?, org.as_deref(), None).await?;
    array(sqlx::query_scalar("select row_to_json(t)::text from (select id,title from private.wiki_reader_templates) t order by title,id").fetch_all(db).await?)
}
