use super::*;
use crate::invoice_repository::schedule_webhooks as webhooks;
type Span = (i64, i64);
fn time(us: i64) -> Result<String> {
    Timestamp::from_microsecond(us).map(utc).map_err(|_| BAD)
}
fn span(r: &PgRow) -> Result<Span> {
    Ok((
        stamp(text(r, "starts_at")?)?.as_microsecond(),
        stamp(text(r, "ends_at")?)?.as_microsecond(),
    ))
}
fn session((start, end): Span) -> Result<Value> {
    Ok(json!({"starts_at":time(start)?,"ends_at":time(end)?}))
}
fn overlaps(slots: &[Span], (a, b): Span) -> bool {
    slots
        .get(slots.partition_point(|(_, end)| *end <= a))
        .is_some_and(|(start, _)| *start < b)
}
pub(super) struct Calendar {
    pub original: Vec<Value>,
    pub offers: Vec<Value>,
    pub target: Vec<Value>,
    remove: Vec<(String, Value, Value)>,
    new: Vec<Span>,
}
impl Calendar {
    pub(super) async fn load(
        db: &mut PgConnection,
        s: &Snapshot,
        c: &PgRow,
        changes: &Patch,
    ) -> Result<Self> {
        let job = text(&s.job, "id")?;
        let claim = text(c, "id")?;
        let teacher = text(c, "lecturer_id")?;
        let mut assigned = BTreeMap::new();
        let mut original = vec![];
        let mut planned = BTreeMap::new();
        let mut offers = vec![];
        for r in &s.sessions {
            let t = span(r)?;
            let mut v = session(t)?;
            v["id"] = json!(text(r, "id")?);
            v["job_id"] = json!(job);
            v["course_session_id"] = json!(r.try_get::<Option<&str>, _>("course_session_id")?);
            if planned.insert(t, v.clone()).is_some() {
                return Err(BAD);
            }
            offers.push(v);
        }
        for r in bounded(sqlx::query("select s.id::text,starts_at::text,ends_at::text from private.correct_slots s where released_at is null order by s.starts_at,s.id limit 61 for update")
 .fetch_all(&mut *db).await?)?{
 let t=span(&r)?;
 let mut v=session(t)?;
 v["id"]=json!(text(&r,"id")?);v["claim_id"]=json!(claim);v["lecturer_id"]=json!(teacher);v["released_at"]=Value::Null;
 if assigned.insert(t,text(&r,"id")?.to_owned()).is_some(){return Err(BAD)}
 original.push(v);
 }
        if assigned.is_empty() || assigned.len() > 60 || assigned.keys().ne(planned.keys()) {
            return Err(BAD);
        }
        let desired = match changes.get("sessions") {
            Some(v) => schedule(v, true)?,
            None => assigned.keys().copied().collect(),
        };
        if desired.is_empty() || desired.windows(2).any(|p| p[0].1 > p[1].0) {
            return Err(BAD);
        }
        let now = Timestamp::now();
        let first = desired[0].0;
        let last = desired.last().ok_or(BAD)?.1;
        if first <= now.as_microsecond()
            || assigned.first_key_value().ok_or(BAD)?.0.0 <= now.as_microsecond()
        {
            return Err(BAD);
        }
        // A missing teacher role takes precedence over calendar blockers.
        // Return a single fact row even when the course has many submissions.
        let (teacher, released, submitted, replaced): (bool, bool, bool, bool) = sqlx::query_as(
            "select exists(select from private.correct_teacher),
                exists(select from private.correct_slots s where released_at is not null
                    and not exists(select from private.correct_outdated o where o.session_id=s.id)),
                exists(select from private.correct_delivery where latest_submission_id is not null),
                exists(select from private.correct_replacement)",
        )
        .fetch_one(&mut *db)
        .await?;
        if !teacher {
            return Err(DENIED);
        }
        if released || submitted || replaced {
            return Err(BAD);
        }
        if flag(&s.job, "requires_contract")? {
            let agreements=bounded(sqlx::query("select id::text,parent_contract_id::text,version as contract_version,effective_from::text,expires_at::text,status,revoked_at is not null revoked from private.correct_agreements limit 50001").fetch_all(&mut *db).await?)?;
            if coverage(&agreements, first, last)?.is_none() {
                return Err(BAD);
            }
        }
        {
            let mut rows=sqlx::query("select starts_at::text,ends_at::text from (
                select starts_at,ends_at from private.correct_other
                union all select starts_at,ends_at from private.correct_calendar
                union all select starts_at,ends_at from private.correct_blocked) busy
                where starts_at<$1::text::timestamptz and ends_at>$2::text::timestamptz limit 50001")
                .bind(time(last)?).bind(time(first)?).fetch(&mut *db);
            let mut count = 0usize;
            while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
                let row = row?;
                count += 1;
                if count > 50000 {
                    return Err(ReadError::TooLarge);
                }
                if overlaps(&desired, span(&row)?) {
                    return Err(STALE);
                }
            }
        }
        let mut result = Self {
            original,
            offers,
            target: desired
                .iter()
                .copied()
                .map(session)
                .collect::<Result<_>>()?,
            remove: vec![],
            new: vec![],
        };
        if assigned.keys().copied().eq(desired.iter().copied()) {
            return Ok(result);
        }
        let run = s.job.try_get::<Option<&str>, _>("course_run_id")?;
        let mut course = BTreeMap::new();
        if let Some(run) = run {
            // Changes to the actual schedule require an untouched course.
            let (
                archived,
                enrolled,
                completed,
                confirmed,
                roll,
                attendance,
                evidence,
                timesheets,
                delivery,
            ): (bool, bool, bool, bool, bool, bool, bool, bool, bool) = sqlx::query_as(
                "select exists(select from private.correct_runs where archived_at is not null),
                    exists(select from private.correct_enrolled),
                    exists(select from private.correct_completed),
                    exists(select from private.correct_readiness where confirmed_at is not null),
                    exists(select from private.correct_roll),
                    exists(select from private.correct_attendance),
                    exists(select from private.correct_evidence),
                    exists(select from private.correct_timesheets),
                    exists(select from private.correct_delivery)",
            )
            .fetch_one(&mut *db)
            .await?;
            if archived
                || enrolled
                || completed
                || confirmed
                || roll
                || attendance
                || evidence
                || timesheets
                || delivery
            {
                return Err(BAD);
            }
            let rows=sqlx::query("select id::text,starts_at::text,ends_at::text from private.correct_courses s order by s.id limit 61 for update").fetch_all(&mut *db).await?;
            if rows.len() != assigned.len() {
                return Err(BAD);
            }
            for row in rows {
                let t = span(&row)?;
                let id = text(&row, "id")?;
                if planned.get(&t).is_none_or(|v| v["course_session_id"] != id) {
                    return Err(BAD);
                }
                let mut full = session(t)?;
                full["id"] = json!(id);
                full["course_run_id"] = json!(run);
                if course.insert(t, full).is_some() {
                    return Err(BAD);
                }
            }
            let links = sqlx::query(
                "select id from private.correct_offer_links order by id limit 61 for update",
            )
            .fetch_all(&mut *db)
            .await?;
            if links.len() != course.len() {
                return Err(BAD);
            }
        } else if result
            .offers
            .iter()
            .any(|o| !o["course_session_id"].is_null())
        {
            return Err(BAD);
        }
        let protected=bounded(sqlx::query_scalar::<_,String>("select session_id::text from private.correct_logs union all select course_session_id::text from private.correct_overrides limit 50001").fetch_all(&mut *db).await?)?.into_iter().collect::<BTreeSet<_>>();
        for (t, slot) in &assigned {
            if desired.binary_search(t).is_ok() {
                continue;
            }
            let row = course.remove(t).unwrap_or_default();
            if protected.contains(slot) || row["id"].as_str().is_some_and(|k| protected.contains(k))
            {
                return Err(BAD);
            }
            result
                .remove
                .push((slot.clone(), row, planned.remove(t).ok_or(INVALID)?));
        }
        result.new = desired
            .into_iter()
            .filter(|t| !assigned.contains_key(t))
            .collect();
        Ok(result)
    }
    pub(super) async fn apply(
        &self,
        db: &mut PgConnection,
        s: &Snapshot,
        c: &PgRow,
        change: &str,
        amendment: &str,
    ) -> Result<()> {
        if self.remove.is_empty() && self.new.is_empty() {
            return Ok(());
        }
        let job = text(&s.job, "id")?;
        let run = s.job.try_get::<Option<&str>, _>("course_run_id")?;
        let now = utc(Timestamp::now());
        let mut schedule_changed = false;
        if run.is_some() {
            webhooks::arm(db, webhooks::Write::Sessions).await?;
        }
        for (slot, course, offer) in &self.remove {
            if let Some(key) = course["id"].as_str() {
                sqlx::query("insert into private.correct_retired(course_session_id,group_id,course_session,offer_sessions) values($1::text::uuid,$2::text::uuid,$3::text::jsonb,$4::text::jsonb)")
 .bind(key).bind(change).bind(course.to_string()).bind(json!([offer]).to_string()).execute(&mut *db).await?;
            }
            let n =
                sqlx::query(crate::invoice_repository::business_activity::DELETED_LIFECYCLE_SLOTS)
                    .bind(job)
                    .bind(offer["id"].as_str().ok_or(INVALID)?)
                    .execute(&mut *db)
                    .await?;
            if n.rows_affected() != 1 {
                return Err(STALE);
            }
            if let Some(key) = course["id"].as_str() {
                if sqlx::query(
                    crate::invoice_repository::business_activity::DELETED_CORRECT_COURSES,
                )
                .bind(key)
                .execute(&mut *db)
                .await?
                .rows_affected()
                    != 1
                {
                    return Err(STALE);
                }
                schedule_changed = true;
            }
            if sqlx::query("update private.correct_slots set released_at=$1::text::timestamptz where id=$2::text::uuid and released_at is null").bind(&now).bind(slot).execute(&mut *db).await?.rows_affected()!=1{return Err(STALE)}
            sqlx::query("insert into private.correct_outdated(session_id,amendment_id) values($1::text::uuid,$2::text::uuid)").bind(slot).bind(amendment).execute(&mut *db).await?;
        }
        for &(a, b) in &self.new {
            let (start, end) = (time(a)?, time(b)?);
            let course: Option<String> = if let Some(run) = run {
                schedule_changed = true;
                Some(
                    sqlx::query_scalar(
                        crate::invoice_repository::business_activity::CREATED_CORRECT_COURSES,
                    )
                    .bind(run)
                    .bind(&start)
                    .bind(&end)
                    .fetch_one(&mut *db)
                    .await?,
                )
            } else {
                None
            };
            sqlx::query(crate::invoice_repository::business_activity::CREATED_LIFECYCLE_SLOTS)
                .bind(job)
                .bind(course)
                .bind(&start)
                .bind(&end)
                .execute(&mut *db)
                .await?;
        }
        if !self.new.is_empty() {
            let spans = self
                .new
                .iter()
                .map(|&(a, b)| Ok((time(a)?, time(b)?)))
                .collect::<Result<Vec<_>>>()?;
            crate::invoice_repository::slot_write::Target::Correction
                .write(db, text(c, "id")?, text(c, "lecturer_id")?, spans)
                .await?;
        }
        if let Some(run) = run {
            webhooks::finish_one(
                db,
                run,
                schedule_changed.then_some(webhooks::Notice::Schedule),
            )
            .await?;
        }
        Ok(())
    }
}
