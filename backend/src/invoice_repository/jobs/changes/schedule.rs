use super::*;
use crate::invoice_repository::{canonical::canonical, training::receipts::fingerprint};
use std::collections::BTreeMap;
type Times = (Timestamp, Timestamp);
// A running session counts as started. Only a strictly later start can
// support a change. An empty schedule has neither property.
#[derive(Default)]
pub(in crate::invoice_repository) struct SchedulePhase {
    pub(in crate::invoice_repository) started: bool,
    pub(in crate::invoice_repository) upcoming: bool,
}

impl SchedulePhase {
    pub(in crate::invoice_repository) fn observe(&mut self, start: Timestamp, now: Timestamp) {
        self.started |= start <= now;
        self.upcoming |= start > now;
    }
}

#[derive(Default)]
struct Offer {
    status: String,
    capacity: i32,
    staff: usize,
    issued: bool,
    external: bool,
    revision: Value,
    times: BTreeMap<String, Times>,
    invalid: bool,
}
#[derive(Default)]
pub(super) struct Course {
    active: bool,
    enrolled: bool,
    restricted: bool,
    phase: SchedulePhase,
    protected: bool,
    locked: BTreeSet<Times>,
    foreign: bool,
    slots: BTreeMap<String, Times>,
    offers: BTreeMap<String, Offer>,
}
impl Course {
    pub(super) fn group(&self) -> bool {
        self.offers.len() > 1 || self.offers.values().any(|o| o.capacity > 1)
    }
    fn single(&self, key: &str) -> Option<&Offer> {
        if !self.active
            || self.enrolled
            || self.phase.started
            || self.foreign
            || self.slots.is_empty()
            || self.offers.len() != 1
        {
            return None;
        }
        self.offers
            .get(key)
            .filter(|s| s.capacity == 1 && !s.invalid && s.times == self.slots)
    }
    pub(super) fn standalone(&self, key: &str) -> bool {
        !self.protected && self.single(key).is_some_and(|o| !o.issued)
    }
    pub(super) fn retire(&self, key: &str, t: Times) -> bool {
        self.slots.len() >= 2
            && !self.locked.contains(&t)
            && self.single(key).is_some_and(|o| {
                !o.external && o.status == "filled" && o.times.values().any(|slot| *slot == t)
            })
    }

    pub(super) fn token(&self) -> Option<String> {
        if self.offers.is_empty() {
            return None;
        }
        let ordered = self
            .offers
            .values()
            .map(|j| &j.revision)
            .collect::<Vec<_>>();
        Some(fingerprint(&canonical(&json!(ordered))))
    }
    pub(super) fn shared(&self) -> bool {
        if !self.active || self.restricted || !self.phase.upcoming || self.foreign {
            return false;
        }
        let mut group = GroupCapacity::default();
        for offer in self.offers.values() {
            group.include(offer.capacity, offer.staff);
        }
        group.editable()
            && self.offers.values().all(|s| {
                !s.external
                    && !s.invalid
                    && s.times == self.slots
                    && staffing_allows_change(s.capacity, s.staff, &s.status, self.phase.started)
            })
    }
}
// Keep the request desk and company action availability on the same
// capacity policy. Invalid and overfilled positions cannot enable edits.
pub(in crate::invoice_repository) const MAX_GROUP: usize = 20;
#[derive(Default)]
pub(in crate::invoice_repository) struct GroupCapacity {
    capacity: usize,
    occupied: bool,
    invalid: bool,
}
impl GroupCapacity {
    pub(in crate::invoice_repository) fn include(&mut self, capacity: i32, staff: usize) {
        let capacity = usize::try_from(capacity).unwrap_or_default();
        self.invalid |= capacity == 0 || staff > capacity;
        self.capacity = self.capacity.saturating_add(capacity);
        self.occupied |= staff != 0;
    }
    pub(in crate::invoice_repository) fn single(&self) -> bool {
        !self.invalid && self.capacity == 1
    }
    pub(in crate::invoice_repository) fn editable(&self) -> bool {
        !self.invalid && self.occupied && (2..=MAX_GROUP).contains(&self.capacity)
    }
}
pub(in crate::invoice_repository) fn staffing_allows_change(
    capacity: i32,
    staffed: usize,
    status: &str,
    started: bool,
) -> bool {
    let Ok(capacity) = usize::try_from(capacity) else {
        return false;
    };
    (staffed == capacity && status == "filled")
        || (staffed < capacity && !started && status == "published")
}

fn times(r: &PgRow) -> Result<Times> {
    Ok((stamp(text(r, "starts_at")?)?, stamp(text(r, "ends_at")?)?))
}
// Use the same change prerequisites for the company UI and the request
// desk. Completion records and readiness also block standalone changes.
pub(in crate::invoice_repository) fn restricted(course: &PgRow) -> Result<bool> {
    Ok(flag(course, "completed")?
        || (flag(course, "active")? && !flag(course, "premium")?)
        || flag(course, "attempts")?
        || flag(course, "documents")?
        || flag(course, "exam")?)
}

pub(super) async fn load(
    db: &mut PgConnection,
    ids: Vec<String>,
) -> Result<HashMap<String, Course>> {
    let mut result = HashMap::new();
    if ids.is_empty() {
        return Ok(result);
    }
    let courses = sqlx::query(
        "select id::text,archived_at is null live,enrolled,active,completed,premium,
          certificates,attempts,documents,exam,ready from private.change_courses
          where id=any($1::text[]::uuid[]) limit 50001",
    )
    .bind(&ids)
    .fetch_all(&mut *db)
    .await?;
    for row in bounded(courses)? {
        let complete = flag(&row, "certificates")? || flag(&row, "ready")?;
        let course = Course {
            active: flag(&row, "live")? && !complete,
            enrolled: flag(&row, "enrolled")?,
            restricted: restricted(&row)?,
            ..Default::default()
        };
        result.insert(text(&row, "id")?.to_owned(), course);
    }
    let now = Timestamp::now();
    for r in bounded(sqlx::query("select course_run_id::text,id::text,starts_at::text,ends_at::text,attendance,history,evidence,delivery,foreign_job from private.change_slots where course_run_id=any($1::text[]::uuid[]) limit 50001").bind(&ids).fetch_all(&mut *db).await?)?{
 let c=result.get_mut(text(&r,"course_run_id")?).ok_or(STALE)?;
 let t=times(&r)?;
 c.phase.observe(t.0, now);
 c.foreign|=flag(&r,"foreign_job")?;
 let protected=flag(&r,"attendance")?||flag(&r,"history")?||flag(&r,"evidence")?;
 c.protected|=protected;
 if protected||flag(&r,"delivery")?{c.locked.insert(t);}
 c.slots.insert(text(&r,"id")?.to_owned(),t);
 }
    let mut owners = HashMap::new();
    let rows = sqlx::query(
        "select run_id::text,id::text,status::text,capacity::integer,lifecycle_version,terms_version,
         issued,requested,request_kind_matches,request_run_matches
         from private.change_offer_facts where run_id=any($1::text[]::uuid[]) limit 50001",
    ).bind(&ids).fetch_all(&mut *db).await?;
    for row in bounded(rows)? {
        let course = text(&row, "run_id")?;
        let key = text(&row, "id")?;
        let status = text(&row, "status")?;
        let capacity = row.try_get::<i32, _>("capacity")?;
        let revision = json!([
            key,
            capacity,
            status,
            row.try_get::<i32, _>("lifecycle_version")?,
            row.try_get::<i32, _>("terms_version")?
        ]);
        let offer = Offer {
            status: status.into(),
            capacity,
            revision,
            issued: flag(&row, "issued")? || flag(&row, "requested")?,
            external: external_request(&row)?,
            ..Offer::default()
        };
        owners.insert(key.to_owned(), course.to_owned());
        result
            .get_mut(course)
            .ok_or(STALE)?
            .offers
            .insert(key.into(), offer);
    }
    let jobs = owners.keys().cloned().collect::<Vec<_>>();
    if jobs.is_empty() {
        return Ok(result);
    }
    for job in bounded(sqlx::query_scalar::<_,String>("select job_id::text from private.change_staffing where job_id=any($1::text[]::uuid[]) limit 50001").bind(&jobs).fetch_all(&mut *db).await?)?{
 result.get_mut(owners.get(&job).ok_or(STALE)?).and_then(|c|c.offers.get_mut(&job)).ok_or(STALE)?.staff+=1;
 }
    for r in bounded(sqlx::query("select job_id::text,course_session_id::text,starts_at::text,ends_at::text from private.change_offer_slots where job_id=any($1::text[]::uuid[]) limit 50001").bind(&jobs).fetch_all(&mut *db).await?)?{
 let key=text(&r,"job_id")?;
 let job=result.get_mut(owners.get(key).ok_or(STALE)?).and_then(|c|c.offers.get_mut(key)).ok_or(STALE)?;
 if let Some(slot)=r.try_get::<Option<&str>,_>("course_session_id")?{
 job.invalid|=job.times.insert(slot.into(),times(&r)?).is_some();
 }else{job.invalid=true;}
 }
    Ok(result)
}
