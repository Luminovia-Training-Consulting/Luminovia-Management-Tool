use super::super::records::instant;
use super::*;
use sqlx::{Row, postgres::PgRow};
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WikiPagesListInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct List {
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_search: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_locale: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_category_id: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_include_archived: Option<bool>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WikiAttachmentsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Links {
    p_page_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WikiCourseTemplatesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Templates {
    p_page_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_organisation_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WikiCourseTemplateChoicesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Choices {
    p_page_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "string | null"))]
    p_organisation_id: Value,
}

fn content(row: &PgRow) -> Result<Value> {
    serde_json::from_str(row.try_get("content")?).map_err(|_| INVALID)
}
fn summary(row: &PgRow) -> Result<Value> {
    let archived: bool = row.try_get("archived")?;
    let editor: bool = row.try_get("editor")?;
    let version: i32 = row.try_get("version")?;
    let published = row.try_get::<Option<i32>, _>("published_version")?;
    let status = if archived {
        "archived"
    } else if published.is_none() {
        "draft"
    } else {
        "published"
    };
    let mut item = json!({"status":status,"version":version,"published_version":published,"has_draft":editor && Some(version)!=published,"updated_at":instant(row.try_get("updated_at")?)?});
    for key in [
        "id",
        "title",
        "locale",
        "category_id",
        "category_label_de",
        "category_label_en",
        "owner_id",
        "owner_name",
    ] {
        item[key] = json!(row.try_get::<Option<&str>, _>(key)?);
    }
    Ok(item)
}
async fn visible(db: &mut PgConnection, page: &str, org: Option<&str>) -> Result<()> {
    context(db, &id(page)?, org, None).await?;
    wire_read_dao::visible(db).await?.ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    let category = p.p_category_id.as_deref().map(id).transpose()?;
    let search = p.p_search.unwrap_or_default();
    let locale = p.p_locale.unwrap_or_default();
    if search.contains('\0') || locale.contains('\0') {
        return Err(BAD);
    }
    let search = crate::invoice_repository::text_case::Case::term(db, &search).await?;
    let rows = wire_read_dao::list(
        db,
        p.p_include_archived.unwrap_or_default(),
        category.as_deref(),
        &locale,
        &search,
    )
    .await?;
    Ok(Value::Array(
        rows.iter().map(summary).collect::<Result<_>>()?,
    ))
}
pub(super) async fn page(db: &mut PgConnection, p: Key) -> Result<Value> {
    visible(db, &p.p_id, None).await?;
    let row = wire_read_dao::page(db).await?.ok_or(DENIED)?;
    let mut item = summary(&row)?;
    item["content"] = content(&row)?;
    Ok(item)
}
pub(super) async fn history(db: &mut PgConnection, p: Key) -> Result<Value> {
    visible(db, &p.p_id, None).await?;
    let rows = crate::invoice_repository::projection_dao::wiki_reader_history()
        .row_all(db)
        .await?;
    let mut history = Vec::with_capacity(rows.len());
    for row in rows {
        history.push(json!({"version":row.try_get::<i32,_>("version")?,"title":row.try_get::<&str,_>("title")?,"locale":row.try_get::<&str,_>("locale")?,
 "editor_name":row.try_get::<Option<&str>,_>("editor_name")?,"created_at":instant(row.try_get("created_at")?)?,"published":row.try_get::<bool,_>("published")?,"content":content(&row)?}));
    }
    Ok(Value::Array(history))
}
pub(super) async fn attachments(db: &mut PgConnection, p: Links) -> Result<Value> {
    visible(db, &p.p_page_id, None).await?;
    let rows = wire_read_dao::attachments(db).await?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(id, version, name)| json!({"id":id,"version_id":version,"name":name}))
            .collect(),
    ))
}
pub(super) async fn access(db: &mut PgConnection, p: Key) -> Result<Value> {
    local_context!(&mut *db, "wiki_link" => id(&p.p_id)?).await?;
    let row = crate::invoice_repository::projection_dao::wiki_reader_attachments()
        .row_optional(db)
        .await?
        .ok_or(DENIED)?;
    let mut item = json!({});
    for field in ["id", "version_id", "name", "mime_type", "sha256"] {
        item[field] = json!(row.try_get::<Option<&str>, _>(field)?);
    }
    Ok(item)
}
pub(super) async fn templates(db: &mut PgConnection, p: Templates) -> Result<Value> {
    let org = p.p_organisation_id.as_deref().map(id).transpose()?;
    visible(db, &p.p_page_id, org.as_deref()).await?;
    let rows = wire_read_dao::templates(db).await?;
    Ok(Value::Array(
        rows.into_iter()
            .map(
                |(id, title, archived)| json!({"template_id":id,"title":title,"archived":archived}),
            )
            .collect(),
    ))
}
pub(super) async fn choices(db: &mut PgConnection, p: Choices) -> Result<Value> {
    let org = optional(p.p_organisation_id)?;
    context(db, &id(&p.p_page_id)?, org.as_deref(), None).await?;
    let rows = wire_read_dao::choices(db).await?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(id, title)| json!({"id":id,"title":title}))
            .collect(),
    ))
}
