//! Scoped company and class selection. An explicit course contact wins over
//! a company default. Never guess between multiple reachable people.
use super::{
    super::{
        links::reachable,
        period::{bounded, stamp},
        pricing::money,
        records::cents,
    },
    *,
};
use crate::invoice_repository::single_capacity::SourceExt as _;
use jiff::Timestamp;
use sqlx::postgres::PgRow;
use std::collections::{BTreeMap, BTreeSet};
mod history;
pub(super) mod rights;
pub(super) use history::lifecycle;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobDispatchOptionsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    p_job_id: String,
    p_organisation_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveJobDispatchInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_job_id: String,
    p_class_id: Option<String>,
    p_expected_version: i32,
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn optional<'a>(r: &'a PgRow, k: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(k)?)
}
fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get::<Option<bool>, _>(key)?.unwrap_or(false))
}
pub(super) async fn scope(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    crate::invoice_repository::projection_dao::dispatch_scope_for_id(key)
        .row_optional(db)
        .await?
        .ok_or(DENIED)
}
fn editable(s: &PgRow) -> Result<bool> {
    Ok((flag(s, "manager")? || flag(s, "company")?)
        && matches!(text(s, "status")?, "draft" | "published" | "filled"))
}
pub(super) async fn contact(
    db: &mut PgConnection,
    key: &str,
    s: &PgRow,
    org: Option<&str>,
    snapshot: bool,
) -> Result<Value> {
    let Some(org) = org else {
        return Ok(Value::Null);
    };
    if !snapshot && (flag(s, "archived")? || optional(s, "course_run_id")?.is_none()) {
        return Ok(Value::Null);
    }
    let rows = bounded(crate::invoice_repository::jobs::access_dao::contacts(db, key, org).await?)?;
    let mut contacts = Vec::new();
    for r in rows {
        let id = text(&r, "id")?;
        let name = text(&r, "name")?;
        let email = optional(&r, "email")?;
        let phone = optional(&r, "phone")?;
        let value = json!({"name":name,"email":email,"phone":phone});
        if !snapshot
            && optional(s, "organisation_id")? == Some(org)
            && optional(&r, "contact_id")? == Some(id)
        {
            return Ok(value);
        }
        if flag(&r, "configured")? {
            if optional(&r, "default_id")? == Some(id) {
                contacts.push(value)
            }
        } else if snapshot {
            return Ok(value);
        } else if reachable(name, email.unwrap_or_default(), phone.unwrap_or_default()) {
            contacts.push(value)
        }
    }
    Ok(if contacts.len() == 1 {
        contacts.pop().ok_or(INVALID)?
    } else {
        Value::Null
    })
}
pub(super) async fn options(db: &mut PgConnection, p: Options) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let org = id(&p.p_organisation_id)?;
    let s = scope(db, &key).await?;
    if !editable(&s)?
        || crate::invoice_repository::row_dao::dispatch_companies(&org)
            .optional(&mut *db)
            .await?
            .is_none()
    {
        return Err(DENIED);
    }
    if optional(&s, "organisation_id")? != Some(&org)
        && (!flag(&s, "manager")? || !rights::load(db, &key, &s).await?.company)
    {
        return Err(DENIED);
    }
    let rows = bounded(
        crate::invoice_repository::projection_dao::dispatch_classes_for_organisation_id(&org)
            .row_all(&mut *db)
            .await?,
    )?;
    let rows = crate::invoice_repository::text_case::named(rows)?;
    let classes = rows.iter().map(class).collect::<Result<Vec<_>>>()?;
    Ok(json!({"classes":classes,"contact":contact(db,&key,&s,Some(&org),false).await?}))
}
fn class(row: &PgRow) -> Result<Value> {
    Ok(
        json!({"id":text(row,"id")?,"name":text(row,"name")?,"meeting_url":optional(row,"meeting_url")?}),
    )
}
pub(super) async fn audit(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    details: Value,
) -> Result<()> {
    crate::invoice_repository::journal_dao::DISPATCH_WRITE_AUDIT
        .record(db, action, key, &details)
        .await?;
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let class_id = p.p_class_id.as_deref().map(id).transpose()?;
    let version: i32 = crate::invoice_repository::projection_dao::dispatch_write_jobs_for_id(&key)
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if version != p.p_expected_version {
        return Err(STALE);
    }
    let next_version = version.checked_add(1).ok_or(STALE)?;
    attach(db, &key, class_id.as_deref()).await?;
    let saved = crate::invoice_repository::jobs::job_revision_dao::advance(
        crate::invoice_repository::jobs::job_revision_dao::Scope::Dispatch,
        &key,
        next_version,
        version,
        crate::invoice_repository::single_capacity::Source::Dispatch
            .capacity(db, &key)
            .await?,
    )
    .save(db)
    .await?
    .ok_or(STALE)?;
    if saved != next_version {
        return Err(STALE);
    }
    audit(db, &key, "job.dispatch_saved", json!({"class_id":class_id})).await?;
    Ok(Value::String(key))
}

pub(super) async fn attach(db: &mut PgConnection, key: &str, class_id: Option<&str>) -> Result<()> {
    let s = scope(db, key).await?;
    let org = text(&s, "organisation_id").map_err(|_| DENIED)?;
    if !editable(&s)? || !flag(&s, "active")? {
        return Err(DENIED);
    }
    let selected = if let Some(id) = class_id {
        let r = crate::invoice_repository::jobs::access_dao::class(db, id, org)
            .await?
            .ok_or(DENIED)?;
        class(&r)?
    } else {
        Value::Null
    };
    let snapshot = contact(db, key, &s, Some(org), true).await?;
    let exists = crate::invoice_repository::row_dao::dispatch_write_details(key)
        .optional(&mut *db)
        .await?
        .is_some();
    crate::invoice_repository::jobs::author_dao::details(
        key,
        org,
        class_id,
        selected["name"].as_str(),
        selected["meeting_url"].as_str(),
        (!snapshot.is_null()).then(|| snapshot.to_string()),
        exists,
    )
    .apply(db)
    .await?;
    Ok(())
}
