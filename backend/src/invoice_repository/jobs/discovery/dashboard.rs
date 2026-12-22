use super::*;
use crate::invoice_repository::contracts::{Prerequisites, Versions, current_versions};
use crate::invoice_repository::subject::Profile;
use std::collections::HashSet;

pub(super) enum Mode {
    Dashboard,
    Recommended(Prerequisites),
}

pub(super) async fn recommendations(
    db: &mut PgConnection,
    open: &HashMap<String, Entry>,
    mode: Mode,
) -> Result<HashSet<String>> {
    let mut topics = Vec::new();
    let mut ids = Vec::new();
    for (key, j) in open {
        if matches!(mode, Mode::Dashboard) && j.subjects.is_empty() {
            continue;
        }
        ids.push(key);
        topics.extend(j.subjects.iter().map(|t| (key.clone(), t.id.clone())));
    }
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let profile = Profile::from_topics(db, topics).await?;
    let mut matched = HashSet::new();
    let mut pending = Vec::new();
    let rows = dao::matches(db, &ids).await?;
    for row in rows {
        let key: String = row.try_get(0)?;
        let job = open.get(&key).ok_or(INVALID)?;
        let end = job.times.iter().map(|p| p.1).max().ok_or(INVALID)?;
        if !profile.matches(&key, &row, end)? {
            continue;
        }
        if matches!(mode, Mode::Recommended(Prerequisites::CheckContract)) {
            pending.push((key, job.times[0].0.as_microsecond(), end.as_microsecond()));
        } else {
            matched.insert(key);
        }
    }
    if !pending.is_empty() {
        let contracts = current_versions(db).await?;
        let mut versions = Versions::new(&contracts)?;
        for (key, first, last) in pending {
            if versions.covering(first, last)?.is_some() {
                matched.insert(key);
            }
        }
    }
    Ok(matched)
}

// Pick one next date per course before filling additional positions. Then
// render the chosen dates in chronological order with their accepted terms.
async fn assignment_overview(
    db: &mut PgConnection,
    now: Timestamp,
) -> Result<(usize, usize, Vec<Value>)> {
    use crate::identifiers::parse_uuid_bytes;
    const DISPLAY: usize = 5;
    // A confirmed assignment without a future session still counts. Keep
    // fee history and titles out of the scan, including for past assignments.
    let mut assignments = HashSet::new();
    let mut seen = HashMap::<[u8; 16], usize>::new();
    let mut count = 0usize;
    let mut selected = std::collections::BTreeMap::new();
    dao::upcoming(db, now, |row| {
        assignments.insert(parse_uuid_bytes(row.try_get(3)?).map_err(|_| INVALID)?);
        if assignments.len() >= LIMIT as usize {
            return Err(ReadError::TooLarge);
        }
        if row.try_get::<Option<&str>, _>(0)?.is_none() {
            return Ok(());
        }
        count += 1;
        if count >= LIMIT as usize {
            return Err(ReadError::TooLarge);
        }
        let job = parse_uuid_bytes(row.try_get(4)?).map_err(|_| INVALID)?;
        let position = seen.entry(job).or_default();
        let rank = (*position, count);
        *position += 1;
        if selected.len() < DISPLAY
            || selected
                .last_key_value()
                .is_some_and(|(worst, _)| rank < *worst)
        {
            selected.insert(rank, row);
            if selected.len() > DISPLAY {
                selected.pop_last();
            }
        }
        Ok(())
    })
    .await?;
    if selected.is_empty() {
        return Ok((assignments.len(), count, Vec::new()));
    }
    let mut ordered: Vec<_> = selected.into_iter().collect();
    ordered.sort_unstable_by_key(|((_, sequence), _)| *sequence);
    let ids = ordered
        .iter()
        .map(|(_, r)| r.try_get::<&str, _>(3))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut claims = HashMap::<String, PgRow>::new();
    for row in amendments::amounts(db, amendments::ScopeFor::Dashboard(&ids)).await? {
        if claims.insert(row.try_get("id")?, row).is_some() {
            return Err(INVALID);
        }
    }
    let mut items = Vec::with_capacity(ordered.len());
    for (_, row) in ordered {
        let claim = claims.get(row.try_get::<&str, _>(3)?).ok_or(INVALID)?;
        let internal: bool = claim.try_get("company_internal")?;
        let fee = if internal
            && claim
                .try_get::<Option<&str>, _>("internal_total")?
                .is_none()
        {
            Value::Null
        } else {
            amendments::total(claim)?
        };
        items.push(json!({"id":row.try_get::<&str,_>(0)?,"starts_at":instant(row.try_get(1)?)?,"ends_at":instant(row.try_get(2)?)?,
 "accepted_fee":fee,"job":{"id":claim.try_get::<&str,_>("job_id")?,"title":claim.try_get::<&str,_>("title")?,"company_internal":internal}}))
    }
    Ok((assignments.len(), count, items))
}

pub(in crate::invoice_repository::jobs) async fn dashboard(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    let actor = Viewer::load(db, true).await?;
    let manager: bool = actor.row.try_get("manager")?;
    let teacher: bool = actor.row.try_get("teacher")?;
    if !manager && !teacher {
        return client_dashboard(db, actor.now).await;
    }
    let until = actor
        .now
        .checked_add(jiff::SignedDuration::from_hours(14 * 24))
        .map_err(|_| INVALID)?;
    let mut expired = 0;
    let mut upcoming = 0;
    let mut open = HashMap::new();
    for (key, j) in load(db, None, true, false).await? {
        if manager {
            if j.date("claim_deadline")?.is_some_and(|t| t <= actor.now) {
                expired += 1
            }
            if j.times.iter().any(|&(t, _)| t >= actor.now && t < until) {
                upcoming += 1
            }
        }
        if j.open(actor.now)? {
            open.insert(key, j);
        }
    }
    let management = if manager {
        let drafts = dao::drafts(db).await?;
        json!({"drafts":drafts,"expired":expired,"upcoming":upcoming})
    } else {
        Value::Null
    };
    let matches = recommendations(db, &open, Mode::Dashboard).await?;
    let count = open.len();
    let mut keys: Vec<_> = open.keys().cloned().collect();
    keys.sort_unstable_by(|a, b| {
        let key = |id: &String| (!matches.contains(id), open[id].times[0].0);
        key(a).cmp(&key(b)).then(a.cmp(b))
    });
    keys.truncate(2);
    let mut delivery = summaries(db, &keys).await?;
    let mut suggestions = vec![];
    for key in keys {
        let mut job = open.remove(&key).ok_or(INVALID)?;
        job.quote(&actor)?;
        suggestions.push(job.render(false, delivery.remove(&key).ok_or(DENIED)?)?);
    }
    let (assignments, sessions, dates) = assignment_overview(db, actor.now).await?;
    Ok(
        json!({"open_count":count,"assignment_count":assignments,"next_session_count":sessions,"next_assignments":dates,
 "matching":!matches.is_empty(),"suggestions":suggestions,"management":management,"as_of":utc(actor.now)}),
    )
}

async fn client_dashboard(db: &mut PgConnection, now: Timestamp) -> Result<Value> {
    use crate::invoice_repository::scheduled::OrderedSlots;
    use std::collections::BTreeMap;

    const DISPLAY_DATES: usize = 5;
    const DISPLAY_OFFERS: usize = 2;

    if !dao::has_role(db, "client").await? {
        return Err(DENIED);
    }

    let until = now
        .checked_add(jiff::SignedDuration::from_hours(14 * 24))
        .map_err(|_| INVALID)?;

    let jobs = dao::company_jobs(db).await?;
    let pending_requests = dao::pending_company_requests(db).await?;

    let mut slots_by_job: HashMap<String, Vec<PgRow>> = HashMap::with_capacity(jobs.len());
    let mut subjects_by_job: HashMap<String, Vec<String>> = HashMap::with_capacity(jobs.len());
    let mut confirmed_by_job: HashMap<String, i32> = HashMap::with_capacity(jobs.len());
    let mut keys = Vec::with_capacity(jobs.len());
    for job in &jobs {
        keys.push(job.try_get::<String, _>("id")?);
    }

    if !keys.is_empty() {
        dao::slots(&mut *db, &keys, |row| {
            let job_id: String = row.try_get("job_id")?;
            slots_by_job.entry(job_id).or_default().push(row);
            Ok(())
        })
        .await?;
        dao::subjects(&mut *db, &keys, |key, subject| {
            subjects_by_job
                .entry(key.to_owned())
                .or_default()
                .push(subject.id);
            Ok(())
        })
        .await?;
        dao::capacity(&mut *db, &keys, |key| {
            *confirmed_by_job.entry(key.to_owned()).or_default() += 1;
            Ok(())
        })
        .await?;
    }

    struct OpenJob<'a> {
        id: String,
        row: &'a PgRow,
        slots: Vec<PgRow>,
        times: Vec<(Timestamp, Timestamp)>,
        confirmed: i32,
        capacity: i32,
        subjects: Vec<String>,
    }

    struct UpcomingRun {
        starts_at: Timestamp,
        ends_at: Timestamp,
        job_id: String,
        course_run_id: Option<String>,
        title: String,
        company_internal: bool,
        session_id: String,
    }

    let mut drafts = pending_requests;
    let mut expired = 0usize;
    let mut upcoming_unfilled = 0usize;
    let mut active_courses = 0usize;
    let mut open_jobs: Vec<OpenJob<'_>> = Vec::new();
    let mut upcoming_runs: Vec<UpcomingRun> = Vec::new();

    for job in &jobs {
        let id = job.try_get::<String, _>("id")?;
        let course_run_id: Option<String> = job.try_get("course_run_id")?;
        let status: &str = job.try_get("status")?;
        let title: &str = job.try_get("title")?;
        let company_internal: bool = job.try_get("company_internal")?;
        let capacity: i32 = job.try_get("capacity")?;
        let confirmed = confirmed_by_job.get(&id).copied().unwrap_or_default();
        let ordered = OrderedSlots::new(slots_by_job.remove(&id).unwrap_or_default())?;
        let times = ordered.times;
        let slots = ordered.rows;

        if status == "draft" {
            drafts += 1;
        }
        if status != "archived" && confirmed > 0 {
            active_courses += 1;
        }
        if status == "published" || status == "filled" {
            for (slot, &(starts_at, ends_at)) in slots.iter().zip(&times) {
                if starts_at >= now {
                    upcoming_runs.push(UpcomingRun {
                        starts_at,
                        ends_at,
                        job_id: id.clone(),
                        course_run_id: course_run_id.clone(),
                        title: title.to_owned(),
                        company_internal,
                        session_id: slot.try_get::<String, _>("id")?,
                    });
                }
            }
        }
        if status == "published" && confirmed < capacity {
            let first = times.first().map(|&(s, _)| s);
            if first.is_some_and(|s| s <= now) {
                expired += 1;
            } else if first.is_some_and(|s| s > now) {
                if times.iter().any(|&(s, _)| s >= now && s < until) {
                    upcoming_unfilled += 1;
                }
                open_jobs.push(OpenJob {
                    subjects: subjects_by_job.remove(&id).unwrap_or_default(),
                    id,
                    row: job,
                    slots,
                    times,
                    confirmed,
                    capacity,
                });
            }
        }
    }

    let next_session_count = upcoming_runs.len();
    if next_session_count >= LIMIT as usize {
        return Err(ReadError::TooLarge);
    }
    upcoming_runs.sort_unstable_by(|a, b| {
        a.starts_at
            .cmp(&b.starts_at)
            .then(a.job_id.cmp(&b.job_id))
            .then(a.session_id.cmp(&b.session_id))
    });
    let mut seen = HashMap::<String, usize>::new();
    let mut selected = BTreeMap::new();
    for (sequence, run) in upcoming_runs.iter().enumerate() {
        let position = seen.entry(run.job_id.clone()).or_default();
        let rank = (*position, sequence);
        *position += 1;
        if selected.len() < DISPLAY_DATES
            || selected
                .last_key_value()
                .is_some_and(|(worst, _)| rank < *worst)
        {
            selected.insert(rank, run);
            if selected.len() > DISPLAY_DATES {
                selected.pop_last();
            }
        }
    }
    let mut ordered_runs: Vec<_> = selected.into_iter().collect();
    ordered_runs.sort_unstable_by_key(|((_, sequence), _)| *sequence);
    let next_assignments: Vec<Value> = ordered_runs
        .into_iter()
        .map(|(_, run)| {
            json!({
                "id": run.session_id,
                "starts_at": utc(run.starts_at),
                "ends_at": utc(run.ends_at),
                "accepted_fee": Value::Null,
                "job": {
                    "id": run.job_id,
                    "course_run_id": run.course_run_id,
                    "title": run.title,
                    "company_internal": run.company_internal,
                }
            })
        })
        .collect();

    let open_count = open_jobs.len() + pending_requests;
    open_jobs.sort_unstable_by(|a, b| a.times[0].0.cmp(&b.times[0].0).then(a.id.cmp(&b.id)));
    open_jobs.truncate(DISPLAY_OFFERS);
    let mut suggestions = Vec::with_capacity(open_jobs.len());
    for open in open_jobs {
        let mut sessions = Vec::with_capacity(open.times.len());
        for (slot, &(start, end)) in open.slots.iter().zip(&open.times) {
            sessions.push(json!({
                "id": slot.try_get::<&str, _>("id")?,
                "job_id": open.id,
                "starts_at": utc(start),
                "ends_at": utc(end),
            }));
        }
        let requirements: Vec<Value> = open
            .subjects
            .into_iter()
            .map(|topic_id| json!({"topic_id": topic_id}))
            .collect();
        let row = open.row;
        suggestions.push(json!({
            "id": open.id,
            "course_run_id": row.try_get::<Option<&str>, _>("course_run_id")?,
            "title": row.try_get::<&str, _>("title")?,
            "description": row.try_get::<&str, _>("description")?,
            "customer_name": row.try_get::<Option<&str>, _>("customer_name")?.unwrap_or_default(),
            "customer_hidden": false,
            "customer_reveal_at": Value::Null,
            "delivery_type": row.try_get::<&str, _>("delivery_type")?,
            "delivery_summary": Value::Null,
            "location": row.try_get::<Option<&str>, _>("location")?.unwrap_or_default(),
            "time_zone": row.try_get::<&str, _>("time_zone")?,
            "status": row.try_get::<&str, _>("status")?,
            "amount": Value::Null,
            "total_amount": Value::Null,
            "currency": row.try_get::<&str, _>("currency")?,
            "rate_unit": row.try_get::<&str, _>("rate_unit")?,
            "terms": "",
            "terms_version": row.try_get::<i32, _>("terms_version")?,
            "requires_contract": false,
            "claim_deadline": Value::Null,
            "capacity": open.capacity,
            "capacity_basis": row.try_get::<&str, _>("capacity_basis")?,
            "created_at": instant(row.try_get::<&str, _>("created_at")?)?,
            "urgent_reopened_at": Value::Null,
            "company_internal": row.try_get::<bool, _>("company_internal")?,
            "job_sessions": sessions,
            "job_requirements": requirements,
            "confirmed_count": open.confirmed,
            "open_positions": (open.capacity - open.confirmed).max(0i32),
        }));
    }

    Ok(json!({
        "open_count": open_count,
        "assignment_count": active_courses,
        "next_session_count": next_session_count,
        "next_assignments": next_assignments,
        "matching": false,
        "suggestions": suggestions,
        "management": {
            "drafts": drafts,
            "expired": expired,
            "upcoming": upcoming_unfilled,
        },
        "as_of": utc(now),
    }))
}
