//! Compare every reviewed row before writing. Lock order follows the single
//! course editor (offers, then runs); edits and audit entries are set writes.
use super::*;
use crate::invoice_repository::{period::stamp, schedule_webhooks as webhooks};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Batch {
    p_items: Vec<Value>,
    p_archive: bool,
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
pub(super) async fn execute(db: &mut PgConnection, p: Batch) -> Result<Value> {
    let count = p.p_items.len();
    if !(2..=50).contains(&count) {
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
    apply(db, keys, &expected, None, p.p_archive).await?;
    Ok(json!(count))
}
pub(super) async fn single(
    db: &mut PgConnection,
    key: String,
    published: bool,
    archived: bool,
) -> Result<()> {
    apply(db, vec![key], &BTreeMap::new(), Some(published), archived).await
}
async fn apply(
    db: &mut PgConnection,
    keys: Vec<String>,
    expected: &BTreeMap<String, Expected>,
    publish: Option<bool>,
    archive: bool,
) -> Result<()> {
    let edition: String =
        sqlx::query_scalar("select edition::text from private.exam_lock_installation for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    sqlx::query("select id from private.exam_lock_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.exam_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select permission from private.reader_grants where permission='courses.manage'")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select set_config('luminovia.archive_ids',$1,true)")
        .bind(format!("{{{}}}", keys.join(",")))
        .execute(&mut *db)
        .await?;
    let jobs = sqlx::query_scalar::<_, String>(
        "select status::text from private.archive_write_offers order by id for update",
    )
    .fetch_all(&mut *db)
    .await?;
    if archive
        && jobs
            .iter()
            .any(|s| matches!(s.as_str(), "published" | "filled"))
    {
        return Err(STALE);
    }
    let rows=sqlx::query("select r.id::text,r.published,r.archived_at::text,r.organisation_id::text from private.archive_write_runs r order by r.id for update").fetch_all(&mut *db).await?;
    if rows.len() != keys.len() {
        return Err(STALE);
    }
    let orgs = if edition != "internal" {
        Some(
            sqlx::query_scalar::<_, String>(
                "select id::text from private.archive_write_company order by id for share",
            )
            .fetch_all(&mut *db)
            .await?
            .into_iter()
            .collect::<BTreeSet<_>>(),
        )
    } else {
        None
    };
    let scheduled = sqlx::query_scalar::<_, String>(
        "select distinct course_run_id::text from private.archive_write_slots",
    )
    .fetch_all(&mut *db)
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
        events.push(
            json!({"milestone":milestone(archive,prior.is_some(),published,was)}).to_string(),
        );
    }
    webhooks::arm(db, webhooks::Write::Run).await?;
    let changed = sqlx::query(
        crate::invoice_repository::taxonomy::arm(
            db,
            crate::invoice_repository::taxonomy::sql::ARCHIVE,
        )
        .await?,
    )
    .bind(&keys)
    .bind(visible)
    .bind(dates)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() != keys.len() as u64 {
        return Err(STALE);
    }
    let opening: Vec<_> = deliveries
        .iter()
        .filter_map(|&(id, notice)| matches!(notice, webhooks::Notice::Publish).then_some(id))
        .collect();
    crate::invoice_repository::taxonomy::owners(db, &opening).await?;
    webhooks::finish(db, &deliveries).await?;
    sqlx::query(crate::admin_activity::ARCHIVE_WRITE_AUDIT)
        .bind(keys)
        .bind(events)
        .execute(db)
        .await?;
    Ok(())
}
