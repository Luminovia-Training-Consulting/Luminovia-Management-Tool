use super::*;
use sqlx::Row;
mod wire_read_dao;

fn size() -> i64 {
    40
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DocumentDiscoveryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_tag: String,
    p_folder: Option<String>,
    p_owner: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_kind: String,
    p_job: Option<String>,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "size")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
pub(super) async fn discover(db: &mut PgConnection, p: Search) -> Result<Value> {
    require(db, crate::invoice_repository::row_dao::filing_actor()).await?;
    let page = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    if p.p_search.chars().count() > 160
        || p.p_tag.chars().count() > 60
        || p.p_folder.as_ref().is_some_and(|s| s.chars().count() > 80)
        || !matches!(
            p.p_kind.as_str(),
            "" | "material" | "chat" | "cv" | "certificate" | "contract" | "invoice" | "avatar"
        )
        || [Some(&p.p_search), Some(&p.p_tag), p.p_folder.as_ref()]
            .into_iter()
            .flatten()
            .any(|s| s.contains('\0'))
    {
        return Err(BAD);
    }
    let case = crate::invoice_repository::text_case::Case::for_terms(
        db,
        &[
            &p.p_search,
            &p.p_tag,
            p.p_folder.as_deref().unwrap_or_default(),
        ],
    )
    .await?;
    let search = catalogue_dao::Search {
        name: (!p.p_search.is_empty()).then(|| case.lower(&p.p_search)),
        tag: case.lower(&p.p_tag),
        folder: p.p_folder.as_deref().map(|value| case.lower(value)),
    };
    let filters = catalogue_dao::Filters {
        owner: p.p_owner.as_deref().map(id).transpose()?,
        kind: (!p.p_kind.is_empty()).then_some(p.p_kind),
        job: p.p_job.as_deref().map(id).transpose()?,
    };
    let rows = catalogue_dao::page(db, &page, filters, Some(search)).await?;
    let cap = usize::try_from(page.limit).map_err(|_| BAD)?;
    let more = rows.len() > cap;
    let items = rows
        .iter()
        .take(cap)
        .map(|row| -> Result<Value> {
            let mut item = index::document(row)?;
            item["client_id"] = json!(row.try_get::<Option<&str>, _>("client_id")?);
            item["message_only"] = json!(row.try_get::<bool, _>("message_only")?);
            // An unlabelled document has no row for this user. Materialize
            // defaults for the returned page only, including version zero.
            let tags = row
                .try_get::<Option<Vec<String>>, _>("personal_tags")?
                .unwrap_or_default();
            item["personal_tags"] = Value::Array(tags.into_iter().map(Value::String).collect());
            item["personal_folder"] = json!(
                row.try_get::<Option<&str>, _>("personal_folder")?
                    .unwrap_or_default()
            );
            item["personal_version"] = json!(
                row.try_get::<Option<i32>, _>("personal_version")?
                    .unwrap_or_default()
            );
            Ok(item)
        })
        .collect::<Result<Vec<_>>>()?;
    let next = if more {
        let last = items.last().ok_or(INVALID)?;
        json!({"at":last["created_at"],"id":last["id"]})
    } else {
        Value::Null
    };
    let mut result = json!({"has_more":more,"next_cursor":next});
    result["items"] = Value::Array(items);
    Ok(result)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RenameDocumentInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Rename {
    p_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "string | null"))]
    p_name: Value,
    p_delete: Option<bool>,
}
// Run after the document lock. A name-only update is allowed even on a
// commercial document. Organisation contracts never enter filing_visible.
async fn deletable(db: &mut PgConnection) -> Result<()> {
    if crate::invoice_repository::row_dao::filing_protected()
        .optional(db)
        .await?
        .is_some()
    {
        // Match the former check constraint without identifying the reference.
        return Err(BAD);
    }
    Ok(())
}

fn valid_name(raw: &Value) -> Result<&str> {
    let name = raw.as_str().ok_or(BAD)?.trim_matches(' ');
    if !(1..=200).contains(&name.chars().count())
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
    {
        return Err(BAD);
    }
    Ok(name)
}

async fn lock_managed(db: &mut PgConnection, key: &str) -> Result<bool> {
    use crate::invoice_repository::builder::{statement, uuid};
    use sea_query::{Expr, ExprTrait, LockType, Query};
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "filing_managed"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

async fn update_managed(
    db: &mut PgConnection,
    key: &str,
    name: Option<&str>,
) -> Result<sqlx::postgres::PgQueryResult> {
    use crate::invoice_repository::builder::{statement, uuid};
    use sea_query::{Expr, ExprTrait, Query};
    let mut query = Query::update();
    query
        .table(("private", "filing_managed"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("deleted_at").is_null());
    if let Some(name) = name {
        query.value("original_name", Expr::val(name));
    } else {
        query.value(
            "deleted_at",
            Expr::val(jiff::Timestamp::now().to_string())
                .cast_as("text")
                .cast_as("timestamptz"),
        );
    }
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args).execute(db).await?)
}

pub(super) async fn rename(db: &mut PgConnection, p: Rename) -> Result<Value> {
    let key = id(&p.p_id)?;
    let delete = p.p_delete.unwrap_or_default();
    target(db, &key, None, None).await?;
    actor(db).await?;
    let own = crate::invoice_repository::row_dao::filing_owned()
        .optional(&mut *db)
        .await?
        .is_some();
    let change = if own {
        let name = valid_name(&p.p_name)?;
        if delete {
            deletable(db).await?;
            crate::invoice_repository::scoped_activity_dao::Scoped::Delete
                .execute(db)
                .await?
        } else {
            crate::invoice_repository::scoped_activity_dao::Scoped::Rename(name)
                .execute(db)
                .await?
        }
    } else if lock_managed(&mut *db, &key).await? {
        if delete {
            deletable(db).await?;
            update_managed(db, &key, None).await?
        } else {
            let name = valid_name(&p.p_name)?;
            update_managed(db, &key, Some(name)).await?
        }
    } else {
        if !delete {
            return Err(DENIED);
        }
        require(db, crate::invoice_repository::row_dao::filing_archive()).await?;
        deletable(db).await?;
        crate::invoice_repository::scoped_activity_dao::Scoped::Archive
            .execute(db)
            .await?
    };
    if change.rows_affected() != 1 {
        return Err(DENIED);
    }
    audit(
        db,
        if delete {
            "document.deleted"
        } else {
            "document.renamed"
        },
        &key,
        json!({}),
    )
    .await?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DocumentOrganisationLabels"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Labels {
    tags: Vec<String>,
    folder: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveDocumentOrganisationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Organise {
    p_document_id: String,
    p_payload: Labels,
    p_expected_version: i32,
}
pub(super) async fn organise(db: &mut PgConnection, p: Organise) -> Result<Value> {
    let key = id(&p.p_document_id)?;
    let folder = p.p_payload.folder.trim_matches(' ');
    let mut tags = p.p_payload.tags;
    if p.p_expected_version < 0
        || tags.len() > 20
        || folder.chars().count() > 80
        || folder.chars().any(char::is_control)
    {
        return Err(BAD);
    }
    for tag in &mut tags {
        *tag = tag.trim_matches(' ').to_owned();
        if !(1..=60).contains(&tag.chars().count()) || tag.chars().any(char::is_control) {
            return Err(BAD);
        }
    }
    // Match the installation's case policy, then keep the byte-smallest
    // spelling per key. A single tag needs neither sorting nor a locale lookup.
    if tags.len() > 1 {
        let case = super::super::text_case::Case::load(db).await?;
        let mut keyed: Vec<_> = tags.into_iter().map(|s| (case.lower(&s), s)).collect();
        keyed.sort_unstable();
        keyed.dedup_by(|a, b| a.0 == b.0);
        tags = keyed.into_iter().map(|(_, tag)| tag).collect();
    }
    target(db, &key, None, None).await?;
    actor(db).await?;
    require(db, crate::invoice_repository::row_dao::filing_label_lock()).await?;
    crate::invoice_repository::context_dao::Lock::actor("document-organisation:", &key)
        .acquire(&mut *db)
        .await?;
    let previous: Option<i32> = crate::invoice_repository::projection_dao::filing_labels()
        .scalar_optional(&mut *db)
        .await?;
    if previous.unwrap_or_default() != p.p_expected_version {
        return Err(STALE);
    }
    let version: i32 = if let Some(current) = previous {
        wire_read_dao::update_labels(
            &mut *db,
            &tags,
            folder,
            current,
            current.checked_add(1).ok_or(STALE)?,
            jiff::Timestamp::now().to_string(),
        )
        .await?
        .ok_or(STALE)?
    } else {
        wire_read_dao::insert_labels(&mut *db, &key, &tags, folder)
            .await?
            .ok_or(STALE)?
    };
    audit(
        db,
        "document.personal_organisation_changed",
        &key,
        json!({}),
    )
    .await?;
    Ok(json!({"version":version,"tags":tags,"folder":folder}))
}
