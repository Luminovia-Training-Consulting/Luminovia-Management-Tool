use super::{BAD, CONFLICT, DENIED, INVALID, Result, context, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DeletionContactChoicesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_plan_id: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_search: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_after_id: Option<String>,
}

pub(super) async fn choices(db: &mut PgConnection, input: Page) -> Result<Value> {
    let search = input
        .p_search
        .as_deref()
        .unwrap_or_default()
        .trim_matches(' ');
    if search.contains('\0') || search.chars().count() > 120 {
        return Err(BAD);
    }
    // Keep the existing database-collated (sort_name, id) cursor. Changing
    // the ordering to byte order would skip names under localized collations.
    let term = if search.is_empty() {
        String::new()
    } else {
        super::super::text_case::Case::load(db).await?.lower(search)
    };
    if term.chars().count() > 120 {
        return Err(BAD);
    }
    let plan = uuid(input.p_plan_id.as_deref().ok_or(BAD)?)?;
    context(db, "luminovia.organisation_deletion_plan", &plan).await?;
    let current = crate::invoice_repository::projection_dao::organisation_contact_plan()
        .row_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    if !current.try_get::<bool, _>("authorised")? {
        return Err(DENIED);
    }
    let reviewed = current
        .try_get::<Option<&str>, _>("reassignment")?
        .map(|wire| serde_json::from_str::<Value>(wire).map_err(|_| INVALID))
        .transpose()?
        .ok_or(BAD)?;
    if current.try_get::<bool, _>("confirmed")?
        || reviewed["compatible"] != true
        || reviewed["course_count"].as_u64().unwrap_or(0) == 0
            && reviewed["company_default_count"].as_u64().unwrap_or(0) == 0
    {
        return Err(BAD);
    }
    if current.try_get::<Option<&str>, _>("source_id")?.is_none() {
        return Err(CONFLICT);
    }

    let after_id = input.p_after_id.as_deref().map(uuid).transpose()?;
    let cursor = if let Some(id) = after_id.as_deref() {
        let name = super::dao::contact_name(db, id, &term)
            .await?
            .ok_or(CONFLICT)?;
        Some((name, id))
    } else {
        None
    };
    let rows = super::dao::choices(db, &term, cursor).await?;
    let next = if rows.len() > 100 {
        Some(rows[99].try_get::<&str, _>("id")?)
    } else {
        None
    };
    let items = rows
        .iter()
        .take(100)
        .map(|row| {
            Ok(json!({
                "id":row.try_get::<&str,_>("id")?,"name":row.try_get::<&str,_>("name")?,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"items":items,"next_cursor":next}))
}
