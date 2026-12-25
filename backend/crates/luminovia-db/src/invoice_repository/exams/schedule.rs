use super::*;
use crate::invoice_repository::exam_write_dao as commands;

mod wire_read_dao;
pub use wire_read_dao::settings_activity_hooks;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveCourseExamScheduleInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_run_id: String,
    p_title: String,
    p_visible_from: String,
    p_starts_at: String,
    p_ends_at: String,
    p_pass_percent: i32,
    p_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCourseExamExtraTimeInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Extra {
    p_run_id: String,
    p_participant_id: String,
    p_extra_minutes: i32,
    p_expected_revision: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ConfirmCourseWithoutExamInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Without {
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
    let (zone, first, last) = wire_read_dao::days(db).await?;
    if zone.to_datetime(start).date() < zone.to_datetime(first).date()
        || zone.to_datetime(end).date() > zone.to_datetime(last).date()
    {
        return Err(BAD);
    }
    let current: Option<i32> = crate::invoice_repository::projection_dao::timed_schedule_exam()
        .scalar_optional(&mut *db)
        .await?;
    if current.unwrap_or(0) != input.p_version
        || crate::invoice_repository::row_dao::timed_schedule_evidence()
            .optional(&mut *db)
            .await?
            .is_some()
    {
        return Err(STALE);
    }
    let next = match current {
        Some(version) => Some(version.checked_add(1).ok_or(STALE)?),
        None => None,
    };
    let schedule = commands::Schedule {
        run: &run,
        title,
        visible: utc(visible),
        start: utc(start),
        end: utc(end),
        pass: input.p_pass_percent,
    };
    if commands::execute(db, schedule.query(next)).await? != 1 {
        return Err(STALE);
    }
    let revision: Option<(i32, bool)> =
        crate::invoice_repository::projection_dao::timed_schedule_settings()
            .record_optional(&mut *db)
            .await?;
    let milestone = crate::invoice_repository::course_hooks::Milestone::ExamScheduleSetting
        .arm(db, revision.is_none_or(|v| !v.1))
        .await?;
    if let Some((n, _)) = revision {
        if commands::execute(
            db,
            commands::Mode::Timed.query(
                n.checked_add(1).ok_or(STALE)?,
                crate::invoice_repository::period::write_time(),
            ),
        )
        .await?
            != 1
        {
            return Err(STALE);
        }
    } else {
        wire_read_dao::create_settings(db, &run).await?;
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
    local_context!(&mut *db, "timed_user" => &participant).await?;
    require(
        db,
        crate::invoice_repository::row_dao::timed_extra_enrolment(),
    )
    .await?;
    let (start, published): (String, bool) =
        crate::invoice_repository::projection_dao::timed_extra_exam()
            .record_optional(&mut *db)
            .await?
            .ok_or(STALE)?;
    if published || jiff::Timestamp::now() >= stamp(&start)? {
        return Err(STALE);
    }
    let (revision, old) = current_allowance(db, dao::Allowance::Extra).await?;
    if old == minutes {
        return Ok(json!(revision));
    }
    if revision != input.p_expected_revision {
        return Err(STALE);
    }
    let next = revision.checked_add(1).ok_or(STALE)?;
    crate::invoice_repository::insert_dao::timed_extra_allowances(
        &mut *db,
        &run,
        participant,
        next,
        minutes,
    )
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
    require(db, crate::invoice_repository::row_dao::timed_lock_actor()).await?;
    crate::invoice_repository::context_dao::Lock::actor("", "")
        .acquire(&mut *db)
        .await?;
    require(db, crate::invoice_repository::row_dao::timed_without_run()).await?;
    if crate::invoice_repository::exam_papers::timed(db, &run).await? {
        return Err(STALE);
    }
    commands::execute(db, commands::ensure(&run)).await?;
    let (version, required, prior): (i32, bool, Option<i32>) =
        crate::invoice_repository::projection_dao::timed_without_settings()
            .record_one(&mut *db)
            .await?;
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
    if commands::execute(
        db,
        commands::Mode::Without.query(next, crate::invoice_repository::period::write_time()),
    )
    .await?
        != 1
    {
        return Err(STALE);
    }
    audit(
        db,
        &run,
        "course.no_exam_confirmed",
        Some(json!({"version":next})),
    )
    .await?;
    Ok(json!(next))
}
