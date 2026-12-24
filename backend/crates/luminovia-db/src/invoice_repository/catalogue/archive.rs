//! Compare every reviewed row before writing. Lock order follows the single
//! course editor (offers, then runs); edits and audit entries are set writes.
use super::*;
use crate::invoice_repository::{period::stamp, schedule_webhooks as webhooks};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ArchiveCourseRunsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Batch {
    p_items: Vec<Value>,
    p_archive: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_admin_override: bool,
}
struct Expected {
    published: bool,
    archived: Option<Timestamp>,
    org: Option<String>,
}
fn nullable(v: &Value, key: &str) -> Result<Option<String>> {
    match v.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        _ => Err(BAD),
    }
}
pub(super) fn milestone(
    archived: bool,
    prior: bool,
    published: bool,
    was_published: bool,
) -> Option<&'static str> {
    match (archived, prior, published, was_published) {
        (true, false, _, _) => Some("archived"),
        (false, true, _, _) => Some("restored"),
        (_, _, true, false) => Some("published"),
        (_, _, false, true) => Some("unpublished"),
        _ => None,
    }
}
pub(super) async fn is_admin_or_owner(db: &mut PgConnection) -> Result<bool> {
    let roles: Vec<String> = crate::invoice_repository::projection_dao::reader_roles()
        .scalar_all(&mut *db)
        .await?;
    Ok(roles
        .iter()
        .any(|r| matches!(r.as_str(), "admin" | "owner")))
}
pub(super) async fn execute(db: &mut PgConnection, p: Batch) -> Result<Value> {
    let count = p.p_items.len();
    let min = if p.p_admin_override { 1 } else { 2 };
    if !(min..=50).contains(&count) {
        return Err(BAD);
    }
    let mut expected = BTreeMap::new();
    for v in p.p_items {
        if v.as_object().is_none_or(|o| o.len() != 4) {
            return Err(BAD);
        }
        let key = id(v["id"].as_str().ok_or(BAD)?)?;
        let published = v["published"].as_bool().ok_or(BAD)?;
        let archived = nullable(&v, "archived_at")?
            .map(|x| x.parse::<Timestamp>().map_err(|_| BAD))
            .transpose()?;
        let org = nullable(&v, "organisation_id")?
            .as_deref()
            .map(id)
            .transpose()?;
        if expected
            .insert(
                key,
                Expected {
                    published,
                    archived,
                    org,
                },
            )
            .is_some()
        {
            return Err(BAD);
        }
    }
    let keys = expected.keys().cloned().collect::<Vec<_>>();
    apply(db, keys, &expected, None, p.p_archive, p.p_admin_override).await?;
    Ok(json!(count))
}
pub(super) async fn single(
    db: &mut PgConnection,
    key: String,
    published: bool,
    archived: bool,
) -> Result<()> {
    apply(
        db,
        vec![key],
        &BTreeMap::new(),
        Some(published),
        archived,
        false,
    )
    .await
}
async fn apply(
    db: &mut PgConnection,
    keys: Vec<String>,
    expected: &BTreeMap<String, Expected>,
    publish: Option<bool>,
    archive: bool,
    admin_override: bool,
) -> Result<()> {
    let edition: String = crate::invoice_repository::projection_dao::exam_lock_installation()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::exam_lock_profile()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::exam_lock_roles()
        .drain(&mut *db)
        .await?;
    if !operations_dao::courses_manage(db).await? {
        return Err(DENIED);
    }
    if admin_override && !is_admin_or_owner(db).await? {
        return Err(DENIED);
    }
    local_context!(&mut *db, "archive_ids" => format!("{{{}}}", keys.join(","))).await?;
    let jobs = crate::invoice_repository::projection_dao::archive_write_offers()
        .scalar_all::<String>(&mut *db)
        .await?;
    if archive
        && !admin_override
        && jobs
            .iter()
            .any(|s| matches!(s.as_str(), "published" | "filled"))
    {
        return Err(STALE);
    }
    let rows = operations_dao::archive_runs(db).await?;
    if rows.len() != keys.len() {
        return Err(STALE);
    }
    let orgs = if edition != "internal" {
        Some(
            crate::invoice_repository::projection_dao::archive_write_company()
                .scalar_all::<String>(&mut *db)
                .await?
                .into_iter()
                .collect::<BTreeSet<_>>(),
        )
    } else {
        None
    };
    let scheduled = operations_dao::scheduled(db)
        .await?
        .into_iter()
        .collect::<BTreeSet<_>>();
    let now = Timestamp::now();
    let mut dates = Vec::with_capacity(keys.len());
    let mut visible = Vec::with_capacity(keys.len());
    let mut events = Vec::with_capacity(keys.len());
    let mut deliveries = Vec::new();
    for (key, row) in keys.iter().zip(&rows) {
        let prior = row
            .try_get::<Option<&str>, _>("archived_at")?
            .map(stamp)
            .transpose()?;
        let was = flag(row, "published")?;
        let org = row.try_get::<Option<String>, _>("organisation_id")?;
        if orgs
            .as_ref()
            .is_some_and(|s| org.as_ref().is_none_or(|o| !s.contains(o)))
        {
            return Err(DENIED);
        }
        if text(row, "id")? != key {
            return Err(STALE);
        }
        if let Some(e) = expected.get(key)
            && (e.archived != prior
                || e.published != was
                || e.org != org
                || archive == prior.is_some())
        {
            return Err(STALE);
        }
        let published = publish.unwrap_or(was);
        if published && !scheduled.contains(key) {
            return Err(BAD);
        }
        if let Some(notice) = webhooks::visibility(was, prior.is_some(), published, archive) {
            deliveries.push((key.as_str(), notice));
        }
        visible.push(published);
        dates.push(archive.then(|| utc(prior.unwrap_or(now))));
        let event = if admin_override {
            json!({"milestone":milestone(archive,prior.is_some(),published,was),"admin_override":true})
        } else {
            json!({"milestone":milestone(archive,prior.is_some(),published,was)})
        };
        events.push(event.to_string());
    }
    webhooks::arm(db, webhooks::Write::Run).await?;
    crate::invoice_repository::taxonomy::arm(db, TaxonomyWrite::Batch.signature()).await?;
    let changed = taxonomy_dao::archive_runs(db, &keys, visible, dates).await?;
    if changed != keys.len() as u64 {
        return Err(STALE);
    }
    let opening: Vec<_> = deliveries
        .iter()
        .filter_map(|&(id, notice)| matches!(notice, webhooks::Notice::Publish).then_some(id))
        .collect();
    crate::invoice_repository::taxonomy::owners(db, &opening).await?;
    webhooks::finish(db, &deliveries).await?;
    crate::invoice_repository::journal_dao::archive_write_audit(db, &keys, &events).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_batch_admin_override_defaults_false_and_accepts_true() {
        let default_batch: Batch = serde_json::from_value(json!({
            "p_items": [],
            "p_archive": true
        }))
        .unwrap();
        assert!(!default_batch.p_admin_override);
        let override_batch: Batch = serde_json::from_value(json!({
            "p_items": [],
            "p_archive": true,
            "p_admin_override": true
        }))
        .unwrap();
        assert!(override_batch.p_admin_override);
    }
}
