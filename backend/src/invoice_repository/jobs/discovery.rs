//! An offer is quoted against the requesting account and its schedule.
//! Only the selected page is expanded into wire objects.
use super::{
    super::{
        access::release_time,
        canonical::canonical,
        period::{bounded, midnight, stamp, utc},
        pricing::{money, quote::Offer},
        records::cents,
        training::{delivery_view::summaries, receipts::fingerprint},
    },
    views::Filters,
    *,
};
use crate::platform_split::Budget;
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use sqlx::postgres::PgRow;
use std::collections::HashMap;
mod dao;
mod dashboard {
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
}
pub(crate) mod ranking {
    use super::*;
    use std::cmp::Ordering;

    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "JobDiscoveryInput"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Search {
        #[serde(default = "default_filters")]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Filters>", optional))]
        p_filters: Filters,
        #[serde(default = "page_size")]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<usize>", optional))]
        p_limit: usize,
        p_cursor: Option<Cursor>,
        #[serde(default, deserialize_with = "card")]
        #[cfg_attr(feature = "ts-bindings", ts(type = "'card'", optional))]
        p_projection: bool,
    }
    fn default_filters() -> Filters {
        Filters {
            zone: "Europe/Berlin".into(),
            sort: "soonest".into(),
            ..Default::default()
        }
    }
    fn page_size() -> usize {
        50
    }
    fn card<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<bool, D::Error> {
        match String::deserialize(d)?.as_str() {
            "card" => Ok(true),
            _ => Err(serde::de::Error::custom("projection")),
        }
    }
    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "JobDiscoveryCursor"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Cursor {
        id: String,
        number: String,
        text: String,
        fingerprint: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
        urgent: bool,
    }
    struct Key {
        id: String,
        micros: i128,
        text: String,
        urgent: bool,
    }
    const SCALE: i128 = 1_000_000;
    const MISSING: i128 = 100_000_000_000_000_000_000 * SCALE;
    fn descending(sort: &str) -> bool {
        matches!(sort, "newest" | "rate_desc" | "total_desc")
    }
    impl Key {
        fn parse(raw: Cursor, context: &str) -> Result<Self> {
            if raw.fingerprint != context
                || raw.text.chars().count() > 400
                || raw.text.contains('\0')
            {
                return Err(BAD);
            }
            let n = raw.number.strip_prefix('-').unwrap_or(&raw.number);
            let (whole, frac) = n.split_once('.').unwrap_or((n, "0"));
            if whole.is_empty()
                || whole.len() > 21
                || frac.is_empty()
                || frac.len() > 6
                || !whole
                    .bytes()
                    .chain(frac.bytes())
                    .all(|b| b.is_ascii_digit())
            {
                return Err(BAD);
            }
            let value = whole.parse::<i128>().map_err(|_| BAD)? * SCALE
                + frac.parse::<i128>().map_err(|_| BAD)? * 10i128.pow(6 - frac.len() as u32);
            Ok(Self {
                id: id(&raw.id)?,
                micros: if raw.number.starts_with('-') {
                    -value
                } else {
                    value
                },
                text: raw.text,
                urgent: raw.urgent,
            })
        }
        fn compare(&self, other: &Self, sort: &str) -> Ordering {
            other.urgent.cmp(&self.urgent).then_with(|| match sort {
                "title" | "customer_asc" | "topic_de_asc" | "topic_en_asc" => {
                    (&self.text, &self.id).cmp(&(&other.text, &other.id))
                }
                _ if descending(sort) => (other.micros, &other.id).cmp(&(self.micros, &self.id)),
                _ => (self.micros, &self.id).cmp(&(other.micros, &other.id)),
            })
        }
        fn emit(&self, context: &str) -> Value {
            let value = self.micros.abs();
            let sign = if self.micros < 0 { "-" } else { "" };
            json!({"id":self.id,"number":format!("{sign}{}.{:06}",value/SCALE,value%SCALE),"text":self.text,"urgent":self.urgent,"fingerprint":context})
        }
    }

    // Merge overlapping busy periods once. Boundary-touching sessions are free.
    type Interval = (Timestamp, Timestamp);
    pub(super) async fn occupied(db: &mut PgConnection) -> Result<Vec<Interval>> {
        let mut periods: Vec<Interval> = vec![];
        dao::busy(db, |start, end| {
            let span = (stamp(start)?, stamp(end)?);
            if let Some(last) = periods.last_mut().filter(|last| last.1 >= span.0) {
                last.1 = last.1.max(span.1);
            } else {
                periods.push(span)
            }
            Ok(())
        })
        .await?;
        Ok(periods)
    }
    struct Criteria {
        f: Filters,
        start: Option<Timestamp>,
        end: Option<Timestamp>,
        busy: Vec<Interval>,
        open: bool,
    }
    impl Criteria {
        async fn new(db: &mut PgConnection, mut f: Filters) -> Result<Self> {
            let zone = TimeZone::get(&f.zone).map_err(|_| BAD)?;
            let boundary = |s: &str, next: bool| -> Result<Option<Timestamp>> {
                if s.is_empty() {
                    return Ok(None);
                }
                let d = s.parse::<Date>().map_err(|_| BAD)?;
                Ok(Some(midnight(
                    if next {
                        d.tomorrow().map_err(|_| BAD)?
                    } else {
                        d
                    },
                    &zone,
                )?))
            };
            let busy = if f.available_only {
                occupied(db).await?
            } else {
                vec![]
            };
            f.q = f.q.to_lowercase();
            f.customer = f.customer.to_lowercase();
            Ok(Self {
                start: boundary(&f.from, false)?,
                end: boundary(&f.to, true)?,
                busy,
                open: f.available_only || !f.include_history,
                f,
            })
        }
        fn matches(&self, j: &Entry, now: Timestamp) -> Result<bool> {
            let f = &self.f;
            if self.open && !j.open(now)? {
                return Ok(false);
            }
            for (field, expected) in [
                ("currency", &f.currency),
                ("status", &f.status),
                ("rate_unit", &f.unit),
            ] {
                if !expected.is_empty() && expected != j.text(field)? {
                    return Ok(false);
                }
            }
            if !f.delivery.is_empty() {
                let mut mode = None;
                for r in &j.slots {
                    let base: Option<&str> = r.try_get("mode")?;
                    let current =
                        if r.try_get::<Option<bool>, _>("overrides_enabled")? == Some(true) {
                            r.try_get::<Option<&str>, _>("override_mode")?.or(base)
                        } else {
                            base
                        };
                    if let Some(v) = current {
                        if mode.is_some_and(|s| s != v) {
                            mode = Some("mixed");
                            break;
                        }
                        mode = Some(v)
                    }
                }
                if mode.unwrap_or(j.text("delivery_type")?) != f.delivery {
                    return Ok(false);
                }
            }
            if !f.topic_ids.is_empty() && !j.subjects.iter().any(|t| f.topic_ids.contains(&t.id)) {
                return Ok(false);
            }
            if (self.start.is_some() || self.end.is_some())
                && !j.times.iter().any(|&(a, b)| {
                    self.start.is_none_or(|s| b > s) && self.end.is_none_or(|e| a < e)
                })
            {
                return Ok(false);
            }
            if conflicts(&self.busy, &j.times) {
                return Ok(false);
            }
            let customer = j.optional("customer_name")?;
            if !f.customer.is_empty()
                && !customer.is_some_and(|c| c.to_lowercase().contains(&f.customer))
            {
                return Ok(false);
            }
            if !f.q.is_empty() {
                let mut hay = format!("{} {}", j.text("title")?, j.text("description")?);
                if let Some(c) = customer {
                    hay.push_str(&format!(
                        " {c} {}",
                        j.optional("location")?.unwrap_or_default()
                    ))
                }
                if !hay.to_lowercase().contains(&f.q)
                    && !j.subjects.iter().any(|t| {
                        format!("{} {} {}", t.de, t.en, t.aliases.join(" "))
                            .to_lowercase()
                            .contains(&f.q)
                    })
                {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        fn rank(&self, j: &Entry) -> Result<Option<Key>> {
            let f = &self.f;
            let duration: i128 = j
                .times
                .iter()
                .map(|(a, b)| i128::from(b.as_microsecond()) - i128::from(a.as_microsecond()))
                .sum();
            let rate = j.fee.map(|b| b.rate);
            let total = j.fee.map(|b| b.total);
            for (value, min, max) in [
                (rate.map(|n| n as f64 / 100.0), f.min_rate, f.max_rate),
                (total.map(|n| n as f64 / 100.0), f.min_total, f.max_total),
                (
                    Some(duration as f64 / 3_600_000_000.0),
                    f.min_hours,
                    f.max_hours,
                ),
            ] {
                if min.is_some_and(|lo| value.is_none_or(|n| n < lo))
                    || max.is_some_and(|hi| value.is_none_or(|n| n > hi))
                {
                    return Ok(None);
                }
            }
            let price = |n: Option<i64>| {
                n.map(|v| i128::from(v) * 10_000)
                    .unwrap_or(if descending(&f.sort) {
                        -MISSING
                    } else {
                        MISSING
                    })
            };
            let micros = match f.sort.as_str() {
                "oldest" | "newest" => i128::from(stamp(j.text("created_at")?)?.as_microsecond()),
                "soonest" => j
                    .times
                    .first()
                    .map_or(MISSING, |(t, _)| i128::from(t.as_microsecond())),
                "duration_asc" => duration,
                "rate_asc" | "rate_desc" => price(rate),
                "total_asc" | "total_desc" => price(total),
                _ => 0,
            };
            let text = match f.sort.as_str() {
                "customer_asc" => j
                    .optional("customer_name")?
                    .unwrap_or_default()
                    .to_lowercase(),
                "topic_de_asc" | "topic_en_asc" => j
                    .subjects
                    .iter()
                    .map(|s| {
                        if f.sort == "topic_de_asc" {
                            s.de.to_lowercase()
                        } else {
                            s.en.to_lowercase()
                        }
                    })
                    .min()
                    .unwrap_or_default(),
                _ => j.text("title")?.to_lowercase(),
            };
            Ok(Some(Key {
                id: j.key()?.into(),
                micros,
                text,
                urgent: j.text("status")? == "published"
                    && j.optional("urgent_reopened_at")?.is_some(),
            }))
        }
    }

    pub(in crate::invoice_repository::jobs) async fn search(
        db: &mut PgConnection,
        p: Search,
    ) -> Result<Value> {
        if !(1..=100).contains(&p.p_limit) {
            return Err(BAD);
        }
        let actor = Viewer::load(db, false).await?;
        let f = p.p_filters.normalized()?;
        let mut filters = json!(&f);
        if let Value::Object(map) = &mut filters {
            for v in map.values_mut() {
                if let Some(n) = v.as_f64().filter(|x| x.fract() == 0.0) {
                    *v = json!(n as i64)
                }
            }
        }
        let context = actor.context(&filters)?;
        let after = p.p_cursor.map(|c| Key::parse(c, &context)).transpose()?;
        let criteria = Criteria::new(db, f).await?;
        let sort = &criteria.f.sort;
        let mut ranked = Vec::new();
        for mut j in load(db, None, criteria.open, true).await?.into_values() {
            if !criteria.matches(&j, actor.now)? {
                continue;
            }
            j.quote(&actor)?;
            if let Some(key) = criteria.rank(&j)?
                && after.as_ref().is_none_or(|k| key.compare(k, sort).is_gt())
            {
                ranked.push((key, j))
            }
        }
        let more = ranked.len() > p.p_limit;
        let compare = |a: &(Key, Entry), b: &(Key, Entry)| a.0.compare(&b.0, sort);
        if more {
            ranked.select_nth_unstable_by(p.p_limit, compare);
            ranked.truncate(p.p_limit)
        }
        ranked.sort_unstable_by(compare);
        let cursor = ranked.last().filter(|_| more).map(|p| p.0.emit(&context));
        let keys: Vec<_> = ranked.iter().map(|(k, _)| k.id.clone()).collect();
        let mut delivery = summaries(db, &keys).await?;
        let mut items = Vec::with_capacity(keys.len());
        for (k, j) in ranked {
            items.push(j.render(p.p_projection, delivery.remove(&k.id).ok_or(DENIED)?)?)
        }
        Ok(
            json!({"items":items,"next_cursor":cursor,"has_more":more,"as_of":utc(actor.now),"filters":filters}),
        )
    }

    pub(super) fn conflicts(busy: &[Interval], times: &[Interval]) -> bool {
        !busy.is_empty()
            && times.iter().any(|&(start, end)| {
                let i = busy.partition_point(|p| p.1 <= start);
                busy.get(i).is_some_and(|p| p.0 < end)
            })
    }
}
pub(crate) mod references;
pub(super) use dashboard::dashboard;
pub(super) use ranking::{Search, search};
const LIMIT: i64 = super::super::MAX_PAYMENTS as i64 + 1;

pub(super) async fn board(db: &mut PgConnection, _: Empty) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    let jobs = dao::board(db).await?;
    let ids: Vec<_> = jobs.iter().map(|j| j.id.as_str()).collect();
    let mut counts = HashMap::<String, usize>::with_capacity(ids.len());
    dao::bookings(db, &ids, |job, status| {
        if let Some(count) = counts.get_mut(job) {
            *count += usize::from(status == "confirmed");
        } else {
            counts.insert(job.to_owned(), usize::from(status == "confirmed"));
        }
    })
    .await?;
    let out = jobs
        .into_iter()
        .map(|j| {
            let count = counts.get(&j.id);
            json!({"id":j.id,"title":j.title,"status":j.status,"version":j.version,
            "capacity":j.capacity,"confirmed_count":count.copied().unwrap_or_default(),
            "can_transition":count.is_none()})
        })
        .collect();
    Ok(Value::Array(out))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobBoardPageInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct BoardPage {
    #[serde(default = "default_board_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<usize>", optional))]
    p_limit: usize,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_before_at: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_before_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_status: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_lecturer_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_confirmed_only: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    pub p_include_lecturers: Option<bool>,
}

fn default_board_limit() -> usize {
    50
}

pub(super) async fn board_page(db: &mut PgConnection, p: BoardPage) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    if !(1..=100).contains(&p.p_limit) || p.p_before_at.is_some() != p.p_before_id.is_some() {
        return Err(BAD);
    }
    if let Some(at) = &p.p_before_at {
        time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339)
            .map_err(|_| BAD)?;
    }
    let before_id = p.p_before_id.as_deref().map(id).transpose()?;
    let status = p
        .p_status
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if status.is_some_and(|value| !matches!(value, "draft" | "published" | "filled" | "archived")) {
        return Err(BAD);
    }
    let search = p
        .p_search
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if search.is_some_and(|value| value.contains('\0') || value.chars().count() > 200) {
        return Err(BAD);
    }
    let lecturer_id = p.p_lecturer_id.as_deref().map(id).transpose()?;

    let mut jobs = dao::board_page(
        db,
        &dao::BoardPageQuery {
            limit: p.p_limit,
            before_at: p.p_before_at.as_deref(),
            before_id: before_id.as_deref(),
            status,
            search,
            lecturer_id: lecturer_id.as_deref(),
            confirmed_only: p.p_confirmed_only.unwrap_or(false),
        },
    )
    .await?;
    let has_more = jobs.len() > p.p_limit;
    jobs.truncate(p.p_limit);

    let ids: Vec<_> = jobs.iter().map(|j| j.id.as_str()).collect();
    let mut counts = HashMap::<String, usize>::with_capacity(ids.len());
    let mut assigned = HashMap::<String, Vec<(String, String)>>::new();
    let mut seen_lecturers = std::collections::HashSet::<(String, String)>::new();
    dao::board_bookings(db, &ids, |booking| {
        let confirmed = booking.status == "confirmed";
        if let Some(count) = counts.get_mut(&booking.job_id) {
            *count += usize::from(confirmed);
        } else {
            counts.insert(booking.job_id.clone(), usize::from(confirmed));
        }
        if confirmed && seen_lecturers.insert((booking.job_id.clone(), booking.lecturer_id.clone()))
        {
            assigned
                .entry(booking.job_id)
                .or_default()
                .push((booking.display_name, booking.lecturer_id));
        }
    })
    .await?;

    let include_lecturers = p
        .p_include_lecturers
        .unwrap_or(p.p_before_at.is_none() && p.p_search.is_none() && p.p_lecturer_id.is_none());
    let lecturers = if include_lecturers {
        dao::board_lecturers(db)
            .await?
            .into_iter()
            .map(|(id, display_name)| json!({ "id": id, "display_name": display_name }))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };

    let mut items = Vec::with_capacity(jobs.len());
    let mut next_before_at = None;
    let mut next_before_id = None;
    for (index, j) in jobs.into_iter().enumerate() {
        let created_at = instant(&j.created_at)?;
        if has_more && index + 1 == p.p_limit {
            next_before_at = Some(created_at.clone());
            next_before_id = Some(j.id.clone());
        }
        let count = counts.get(&j.id);
        let mut job_lecturers = assigned.remove(&j.id).unwrap_or_default();
        job_lecturers.sort_unstable_by(|a, b| {
            a.0.to_lowercase()
                .cmp(&b.0.to_lowercase())
                .then_with(|| a.0.cmp(&b.0))
                .then_with(|| a.1.cmp(&b.1))
        });
        let assigned_lecturers = job_lecturers
            .into_iter()
            .map(|(display_name, id)| json!({ "id": id, "display_name": display_name }))
            .collect::<Vec<_>>();
        items.push(json!({
            "id": j.id,
            "title": j.title,
            "status": j.status,
            "version": j.version,
            "capacity": j.capacity,
            "confirmed_count": count.copied().unwrap_or_default(),
            "can_transition": count.is_none(),
            "created_at": created_at,
            "course_run_id": j.course_run_id,
            "assigned_lecturers": assigned_lecturers,
        }));
    }

    Ok(json!({
        "items": items,
        "has_more": has_more,
        "next_before_at": next_before_at,
        "next_before_id": next_before_id,
        "lecturers": lecturers,
    }))
}

struct Viewer {
    row: PgRow,
    now: Timestamp,
    claim: bool,
}
impl Viewer {
    async fn load(db: &mut PgConnection, detail: bool) -> Result<Self> {
        let now = Timestamp::now();
        let row = dao::identity(db).await?.ok_or(DENIED)?;
        let manager: bool = row.try_get("manager")?;
        let teacher: bool = row.try_get("teacher")?;
        if !detail && !(manager || teacher) {
            return Err(DENIED);
        }
        Ok(Self {
            now,
            claim: teacher || (manager && row.try_get("admin")?),
            row,
        })
    }
    fn context(&self, filters: &Value) -> Result<String> {
        let role = if self.claim {
            candidates::role_version(1, &self.row)?.to_string()
        } else {
            "manager".to_owned()
        };
        let policy = self
            .row
            .try_get::<Option<&str>, _>("policy_version")?
            .unwrap_or("unconfigured");
        let actor: &str = self.row.try_get("id")?;
        let context = fingerprint(&format!("{actor}:{role}:{policy}"));
        Ok(fingerprint(&format!("{}:{context}", canonical(filters))))
    }
}

struct Subject {
    id: String,
    de: String,
    en: String,
    aliases: Vec<String>,
}
struct Entry {
    job: PgRow,
    slots: Vec<PgRow>,
    times: Vec<(Timestamp, Timestamp)>,
    subjects: Vec<Subject>,
    confirmed: i32,
    fee: Option<Budget>,
    version: i32,
    reveal: Option<Timestamp>,
}
impl Entry {
    fn key(&self) -> Result<&str> {
        Ok(self.job.try_get("id")?)
    }
    fn text(&self, key: &str) -> Result<&str> {
        Ok(self.job.try_get(key)?)
    }
    fn optional(&self, key: &str) -> Result<Option<&str>> {
        Ok(self.job.try_get(key)?)
    }
    fn date(&self, key: &str) -> Result<Option<Timestamp>> {
        self.optional(key)?.map(stamp).transpose()
    }
    fn flag(&self, key: &str) -> Result<bool> {
        Ok(self.job.try_get(key)?)
    }
    fn capacity(&self) -> Result<i32> {
        Ok(self.job.try_get("capacity")?)
    }
    fn open(&self, now: Timestamp) -> Result<bool> {
        Ok(self.text("status")? == "published"
            && self.date("claim_deadline")?.is_none_or(|d| d > now)
            && self.times.first().is_some_and(|(s, _)| *s > now)
            && self.confirmed < self.capacity()?)
    }
    fn quote(&mut self, actor: &Viewer) -> Result<()> {
        if !self.flag("visible")? {
            return Ok(());
        }
        let split = self.optional("pricing_mode")? == Some("role_split");
        if split && actor.claim {
            self.version = candidates::terms(&self.job, &actor.row)?
        }
        if self.flag("company_internal")? {
            return Ok(());
        }
        self.fee = if !split {
            Some(Budget {
                rate: cents(self.text("amount")?)?,
                total: cents(self.text("total_amount")?)?,
            })
        } else if actor.claim {
            Offer::from_times(&self.job, &self.slots, &self.times)?.for_teacher(&actor.row)?
        } else {
            None
        };
        Ok(())
    }
    fn render(&self, card: bool, delivery: Value) -> Result<Value> {
        let limited = !self.flag("visible")?;
        let hidden = !limited && !self.flag("released")?;
        let published = self.text("status")? == "published";
        let description = self.text("description")?;
        let preview = if card && description.chars().nth(480).is_some() {
            format!("{}…", description.chars().take(480).collect::<String>())
        } else {
            description.to_owned()
        };
        let mut item = json!({"id":self.key()?,"title":self.text("title")?,"description":preview,
 "customer_name":self.optional("customer_name")?.unwrap_or_default(),"location":self.optional("location")?.unwrap_or_default(),
 "delivery_type":self.text("delivery_type")?,"time_zone":self.text("time_zone")?,"status":self.text("status")?,
 "currency":self.text("currency")?,"total_amount":self.fee.as_ref().map(|f|money(f.total.into())).transpose()?});
        if limited {
            item["dispatch_only"] = json!(true)
        } else {
            item["customer_hidden"] = json!(hidden);
            item["company_internal"] = json!(self.flag("company_internal")?);
            item["delivery_summary"] = delivery;
            item["urgent_reopened_at"] = json!(self.date("urgent_reopened_at")?.map(utc));
        }
        if card {
            item["first_starts_at"] = json!(self.times.first().map(|p| utc(p.0)));
            item["session_count"] = json!(self.times.len());
            return Ok(item);
        }
        if !limited {
            item["customer_reveal_at"] = json!(self.reveal.map(utc))
        }
        let mut sessions = Vec::with_capacity(self.times.len());
        for (r, &(start, end)) in self.slots.iter().zip(&self.times) {
            sessions.push(json!({"id":r.try_get::<&str,_>("id")?,"job_id":self.key()?,"starts_at":utc(start),"ends_at":utc(end)}));
        }
        let requirements: Vec<_> = self
            .subjects
            .iter()
            .map(|s| json!({"topic_id":s.id}))
            .collect();
        let capacity = self.capacity()?;
        let extra = json!({"amount":self.fee.as_ref().map(|f|money(f.rate.into())).transpose()?,"rate_unit":self.text("rate_unit")?,
 "terms":self.optional("terms")?.unwrap_or_default(),"terms_version":self.version,"requires_contract":self.job.try_get::<Option<bool>,_>("requires_contract")?.unwrap_or_default(),
 "claim_deadline":self.date("claim_deadline")?.map(utc),"capacity":capacity,"capacity_basis":self.text("capacity_basis")?,
 "created_at":instant(self.text("created_at")?)?,"job_sessions":sessions,"job_requirements":requirements,"confirmed_count":self.confirmed,
 "open_positions":if published{(capacity-self.confirmed).max(0)}else{0}});
        if let (Value::Object(target), Value::Object(extra)) = (&mut item, extra) {
            target.extend(extra)
        }
        Ok(item)
    }
}

async fn load(
    db: &mut PgConnection,
    key: Option<&str>,
    active: bool,
    exclude_own: bool,
) -> Result<HashMap<String, Entry>> {
    let rows = dao::jobs(db, key, active, exclude_own).await?;
    let mut entries = HashMap::with_capacity(rows.len());
    for job in rows {
        entries.insert(
            job.try_get::<String, _>("id")?,
            Entry {
                version: job.try_get("terms_version")?,
                job,
                slots: vec![],
                times: vec![],
                subjects: vec![],
                confirmed: 0,
                fee: None,
                reveal: None,
            },
        );
    }
    if entries.is_empty() {
        return Ok(entries);
    }
    let keys: Vec<_> = entries.keys().cloned().collect();
    dao::slots(db, &keys, |row| {
        let entry = entries
            .get_mut(row.try_get::<&str, _>("job_id")?)
            .ok_or(INVALID)?;
        entry.slots.push(row);
        Ok(())
    })
    .await?;
    for entry in entries.values_mut() {
        let ordered = crate::invoice_repository::scheduled::OrderedSlots::new(std::mem::take(
            &mut entry.slots,
        ))?;
        entry.slots = ordered.rows;
        entry.times = ordered.times;
    }
    dao::subjects(db, &keys, |key, subject| {
        entries.get_mut(key).ok_or(INVALID)?.subjects.push(subject);
        Ok(())
    })
    .await?;
    dao::capacity(db, &keys, |key| {
        entries.get_mut(key).ok_or(INVALID)?.confirmed += 1;
        Ok(())
    })
    .await?;
    Ok(entries)
}
pub(super) async fn detail(db: &mut PgConnection, p: Job) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let actor = Viewer::load(db, true).await?;
    let mut job = load(db, Some(&key), false, false)
        .await?
        .remove(&key)
        .ok_or(DENIED)?;
    job.quote(&actor)?;
    if !job.flag("visible")? {
        return job.render(false, Value::Null);
    }
    if !job.flag("released")?
        && job.flag("assigned")?
        && let Some(row) = dao::release(db, &key).await?
    {
        job.reveal = release_time(db, &row).await?.filter(|t| *t > actor.now);
    }
    let summary = summaries(db, std::slice::from_ref(&key))
        .await?
        .remove(&key)
        .ok_or(DENIED)?;
    job.render(false, summary)
}
