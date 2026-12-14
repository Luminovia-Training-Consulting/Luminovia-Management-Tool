use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_run_id: String,
    p_title: String,
    p_visible_from: String,
    p_starts_at: String,
    p_ends_at: String,
    p_pass_percent: i32,
    p_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Extra {
    p_run_id: String,
    p_participant_id: String,
    p_extra_minutes: i32,
    p_expected_revision: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Without {
    p_run_id: String,
    p_expected_version: i32,
}

fn time(input: &str) -> Result<Timestamp> {
    let at = input.parse::<Timestamp>().map_err(|_| BAD)?;
    Timestamp::from_microsecond(at.as_microsecond()).map_err(|_| BAD)
}

pub(super) async fn save(db: &mut PgConnection, input: Save) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    lock(db, &run, false).await?;
    let title = input.p_title.trim_matches(' ');
    let visible = time(&input.p_visible_from)?;
    let start = time(&input.p_starts_at)?;
    let end = time(&input.p_ends_at)?;
    if title.contains('\0')
        || !(1..=160).contains(&title.chars().count())
        || !(0..=100).contains(&input.p_pass_percent)
        || visible > start
        || start >= end
    {
        return Err(BAD);
    }
    // The writer view binds every session to the same run and time zone.
    let (zone, first, last) = {
        let mut days = sqlx::query_as::<_, (String, String, String)>(
            "select time_zone,starts_at::text,ends_at::text from private.timed_days",
        )
        .fetch(&mut *db);
        let (zone, first, last) = std::future::poll_fn(|cx| days.as_mut().poll_next(cx))
            .await
            .ok_or(BAD)??;
        let mut first = stamp(&first)?;
        let mut last = stamp(&last)?;
        while let Some(row) = std::future::poll_fn(|cx| days.as_mut().poll_next(cx)).await {
            let (name, opens, closes) = row?;
            if name != zone {
                return Err(INVALID);
            }
            first = first.min(stamp(&opens)?);
            last = last.max(stamp(&closes)?);
        }
        (TimeZone::get(&zone).map_err(|_| INVALID)?, first, last)
    };
    if zone.to_datetime(start).date() < zone.to_datetime(first).date()
        || zone.to_datetime(end).date() > zone.to_datetime(last).date()
    {
        return Err(BAD);
    }
    let current: Option<i32> =
        sqlx::query_scalar("select version from private.timed_schedule_exam for update")
            .fetch_optional(&mut *db)
            .await?;
    if current.unwrap_or(0) != input.p_version
        || sqlx::query("select id from private.timed_schedule_evidence")
            .fetch_optional(&mut *db)
            .await?
            .is_some()
    {
        return Err(STALE);
    }
    if let Some(version) = current {
        sqlx::query(
            "update private.timed_schedule_exam set title=$1,visible_from=$2::text::timestamptz,
 starts_at=$3::text::timestamptz,ends_at=$4::text::timestamptz,pass_percent=$5,version=$6",
        )
        .bind(title)
        .bind(utc(visible))
        .bind(utc(start))
        .bind(utc(end))
        .bind(input.p_pass_percent)
        .bind(version.checked_add(1).ok_or(STALE)?)
        .execute(&mut *db)
        .await?;
    } else {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_TIMED_SCHEDULE_EXAM)
            .bind(&run)
            .bind(title)
            .bind(utc(visible))
            .bind(utc(start))
            .bind(utc(end))
            .bind(input.p_pass_percent)
            .execute(&mut *db)
            .await?;
    }
    let revision: Option<(i32, bool)> =
        sqlx::query_as("select version,required from private.timed_schedule_settings for update")
            .fetch_optional(&mut *db)
            .await?;
    let milestone = crate::invoice_repository::course_hooks::Milestone::ExamSetting
        .arm(db, revision.is_none_or(|v| !v.1))
        .await?;
    if let Some((n, _)) = revision {
        sqlx::query("update private.timed_schedule_settings set required=true,version=$1,updated_by=auth.uid(),
 updated_at=clock_timestamp(),allow_untimed_papers=false").bind(n.checked_add(1).ok_or(STALE)?).execute(&mut *db).await?;
    } else {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_TIMED_SCHEDULE_SETTINGS)
            .bind(&run)
            .execute(&mut *db)
            .await?;
    }
    milestone.finish(db, &run).await?;
    audit(db, &run, "course_exam.schedule_saved", None).await?;
    Ok(Value::Bool(true))
}

pub(super) async fn extra(db: &mut PgConnection, input: Extra) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    if !lock(db, &run, false).await?.manager {
        return Err(DENIED);
    }
    let participant = id(&input.p_participant_id)?;
    let minutes = input.p_extra_minutes;
    if !(0..=480).contains(&minutes) || input.p_expected_revision < 0 {
        return Err(BAD);
    }
    sqlx::query("select set_config('luminovia.timed_user',$1,true)")
        .bind(&participant)
        .execute(&mut *db)
        .await?;
    require(
        db,
        "select user_id from private.timed_extra_enrolment for share",
    )
    .await?;
    let (start, now, published): (String, String, bool) = sqlx::query_as(
        "select starts_at::text,clock_timestamp()::text,
 published_at is not null from private.timed_extra_exam for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(STALE)?;
    if published || stamp(&now)? >= stamp(&start)? {
        return Err(STALE);
    }
    let (revision,old):(i32,i32)=sqlx::query_as("select revision,extra_minutes::integer from private.timed_extra_allowances order by revision desc limit 1")
 .fetch_optional(&mut *db).await?.unwrap_or((0,0));
    if old == minutes {
        return Ok(json!(revision));
    }
    if revision != input.p_expected_revision {
        return Err(STALE);
    }
    let next = revision.checked_add(1).ok_or(STALE)?;
    sqlx::query(
        "insert into private.timed_extra_allowances(run_id,participant_id,revision,extra_minutes)
 values($1::text::uuid,$2::text::uuid,$3,$4)",
    )
    .bind(&run)
    .bind(participant)
    .bind(next)
    .bind(minutes)
    .execute(&mut *db)
    .await?;
    audit(db, &run, "course_exam.time_allowance_revised", None).await?;
    Ok(json!(next))
}

pub(super) async fn without(db: &mut PgConnection, input: Without) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    context(db, &run).await?;
    if input.p_expected_version < 0 {
        return Err(DENIED);
    }
    require(db, "select id from private.timed_lock_actor for share").await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended(auth.uid()::text,0))")
        .execute(&mut *db)
        .await?;
    require(db, "select id from private.timed_without_run for share").await?;
    let row = sqlx::query("select written,timed,paper,required from private.timed_preparation")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if flag(&row, "written")?
        || (row.try_get::<Option<bool>, _>("required")?.unwrap_or(true)
            && (flag(&row, "timed")? || flag(&row, "paper")?))
    {
        return Err(STALE);
    }
    sqlx::query(crate::invoice_repository::business_activity::CREATED_TIMED_WITHOUT_SETTINGS)
        .bind(&run)
        .execute(&mut *db)
        .await?;
    let (version,required,prior):(i32,bool,Option<i32>)=sqlx::query_as("select version,required,without_exam_version from private.timed_without_settings for update")
 .fetch_one(&mut *db).await?;
    if required {
        return Err(STALE);
    }
    if prior == Some(version)
        && (input.p_expected_version == version
            || input.p_expected_version.checked_add(1) == Some(version))
    {
        return Ok(json!(version));
    }
    if version != input.p_expected_version {
        return Err(STALE);
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    sqlx::query("update private.timed_without_settings set without_exam_version=$1,version=$1,updated_by=auth.uid(),updated_at=clock_timestamp()")
 .bind(next).execute(&mut *db).await?;
    audit(
        db,
        &run,
        "course.no_exam_confirmed",
        Some(json!({"version":next})),
    )
    .await?;
    Ok(json!(next))
}
