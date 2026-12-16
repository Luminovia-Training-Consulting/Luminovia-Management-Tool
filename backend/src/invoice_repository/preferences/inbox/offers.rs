//! An offer notice must still represent the complete published course.
//! Visibility, audience and opt-outs are enforced by the recipient-scoped view.
#[path = "schedule_dao.rs"]
mod schedule_dao;
use super::*;
use sqlx::postgres::PgRow;
type Slots = BTreeSet<(String, Timestamp, Timestamp)>;

pub(super) async fn resolve(
    db: &mut PgConnection,
    s: &Scope,
    rows: &[Notice],
    out: &mut Targets,
) -> Result<()> {
    let ids = selected(rows, &["course_offer_published"]);
    if ids.is_empty() {
        return Ok(());
    }
    let mut offers = BTreeMap::<String, PgRow>::new();
    for row in crate::invoice_repository::projection_dao::notice_offers_for_many_id(&ids)
        .row_all(&mut *db)
        .await?
    {
        if row.try_get::<&str, _>("status")? != "published" || row.try_get::<bool, _>("urgent")? {
            continue;
        }
        if !crate::invoice_repository::vacancies::before_deadline(
            row.try_get("claim_deadline")?,
            s.at,
        )? {
            continue;
        }
        offers.insert(row.try_get("id")?, row);
    }
    if offers.is_empty() {
        return Ok(());
    }
    let keys = offers.keys().map(String::as_str).collect::<Vec<_>>();
    let mut slots = BTreeMap::<String, (Slots, Slots)>::new();
    let mut incomplete = BTreeSet::<String>::new();
    for r in schedule_dao::schedules(db, &keys).await? {
        let job: String = r.try_get("id")?;
        let Some(slot) = r.try_get("slot")? else {
            incomplete.insert(job);
            continue;
        };
        let start = stamp(r.try_get("starts_at")?)?;
        let end = stamp(r.try_get("ends_at")?)?;
        if start <= s.at || end <= start {
            incomplete.insert(job);
            continue;
        }
        let pair = slots.entry(job.clone()).or_default();
        let group = if r.try_get("plan")? {
            &mut pair.1
        } else {
            &mut pair.0
        };
        if !group.insert((slot, start, end)) {
            incomplete.insert(job);
        }
    }

    for n in rows.iter().filter(|n| n.kind == "course_offer_published") {
        let Some(k) = &n.resource else { continue };
        let (Some((actual, plan)), Some(offer)) = (slots.get(k), offers.get(k)) else {
            continue;
        };
        if incomplete.contains(k) || actual != plan {
            continue;
        }
        if !actual.is_empty() {
            out.put(n, format!("/jobs/{k}"), offer.try_get("title")?);
        }
    }
    Ok(())
}
