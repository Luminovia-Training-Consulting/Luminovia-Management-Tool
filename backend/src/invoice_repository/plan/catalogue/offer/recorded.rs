use super::*;
use crate::invoice_repository::{contracts, period::stamp};
mod wire_read_dao;
pub(super) async fn staff(db: &mut PgConnection, run: &str, person: &str) -> Result<()> {
    local_context!(&mut *db, "plan_lecturer" => person).await?;
    wire_read_dao::staff(db, run, person).await?;
    Ok(())
}
pub(super) async fn clear(db: &mut PgConnection) -> Result<()> {
    wire_read_dao::clear(db).await?;
    Ok(())
}
async fn eligible(db: &mut PgConnection, explicit: bool) -> Result<()> {
    let q = wire_read_dao::eligibility(db).await?.ok_or(BAD)?;
    if q.try_get::<bool, _>("blocked")? || !explicit && !q.try_get::<bool, _>("roster")? {
        return Err(BAD);
    }
    let slots = crate::invoice_repository::projection_dao::plan_cat_sessions()
        .record_all::<(String, String)>(&mut *db)
        .await?;
    if slots.len() > 60 {
        return Err(BAD);
    }
    let now = Timestamp::now().as_microsecond();
    let mut started = false;
    let (mut first, mut last) = (i64::MAX, i64::MIN);
    for (a, b) in slots {
        let (a, b) = (stamp(&a)?.as_microsecond(), stamp(&b)?.as_microsecond());
        if a >= b {
            return Err(BAD);
        }
        started |= a <= now;
        if b > now {
            first = first.min(a.max(now));
            last = last.max(b)
        }
    }
    if !started {
        return Err(BAD);
    }
    if first < last {
        let now = Timestamp::from_microsecond(now)
            .map_err(|_| BAD)?
            .to_string();
        if wire_read_dao::overlap(db, &now).await?.is_some() {
            return Err(BAD);
        }
        if crate::invoice_repository::row_dao::plan_cat_exempt()
            .optional(&mut *db)
            .await?
            .is_none()
        {
            crate::invoice_repository::projection_dao::plan_cat_cv()
                .row_optional(&mut *db)
                .await?
                .ok_or(BAD)?;
            let list = crate::invoice_repository::projection_dao::plan_cat_contracts()
                .row_all(db)
                .await?;
            if list.len() > 4096 || contracts::coverage(&list, first, last)?.is_none() {
                return Err(BAD);
            }
        }
    }
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, input: Offer<'_>) -> Result<String> {
    let v = input.offer;
    keys(
        v,
        "linked_course title description audience publication terms assignee topics",
    )?;
    let run = input.run.ok_or(BAD)?;
    let terms = v["terms"].as_str().ok_or(BAD)?.trim_matches(' ');
    if !input.publish
        || v["linked_course"] != true
        || v["audience"] != "company"
        || !(1..=12000).contains(&terms.chars().count())
        || v.get("title").is_some_and(|s| {
            s.as_str()
                .is_none_or(|s| !(1..=200).contains(&s.trim_matches(' ').chars().count()))
        })
        || v.get("description")
            .is_some_and(|s| s.as_str().is_none_or(|s| s.chars().count() > 12000))
    {
        return Err(BAD);
    }
    wire_read_dao::actor(db).await?.ok_or(DENIED)?;
    let r=sqlx::query("select r.delivery_type,r.time_zone,r.venue,r.published,t.title,t.description,c.name from private.plan_cat_runs r join private.plan_cat_templates t on t.id=r.template_id cross join private.plan_cat_company c where r.id=$1::text::uuid for update of r for share of t,c").bind(run).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let person = finish::assignee(db, v, true).await?.ok_or(BAD)?;
    let direct = v["assignee"].get("account_id").is_some();
    {
        use crate::invoice_repository::context_dao::{Lock, Marker};
        Lock::key(&person)
            .with(db, [Marker::text("luminovia.plan_lecturer", &person)])
            .await?;
    }
    if direct {
        staff(db, run, &person).await?
    }
    eligible(db, direct).await?;
    let title = v["title"]
        .as_str()
        .map(|s| s.trim_matches(' '))
        .unwrap_or(r.try_get("title")?);
    let desc = v["description"]
        .as_str()
        .or(r.try_get::<Option<&str>, _>("description")?)
        .unwrap_or_default();
    crate::invoice_repository::period::arm_stored_zone(db, r.try_get("time_zone")?).await?;
    let (job, version): (String, i32) =
        sqlx::query_as(crate::invoice_repository::business_activity::CREATED_PLAN_CAT_RECORDS)
            .bind(run)
            .bind(title)
            .bind(desc)
            .bind(r.try_get::<&str, _>("name")?)
            .bind(r.try_get::<&str, _>("delivery_type")?)
            .bind(r.try_get::<Option<&str>, _>("venue")?)
            .bind(r.try_get::<&str, _>("time_zone")?)
            .bind(terms)
            .fetch_one(&mut *db)
            .await?;
    local_context!(&mut *db, "plan_job" => &job).await?;
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_CREATED_PLAN_CAT_SLOTS)
        .bind(&job)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        crate::invoice_repository::taxonomy::topics(
            db,
            &input.ids,
            crate::invoice_repository::taxonomy::sql::PLAN_JOB,
        )
        .await?,
    )
    .bind(&job)
    .bind(input.ids)
    .execute(&mut *db)
    .await?;
    let request = crate::invoice_repository::request_keys::stable(&format!(
        "recorded-course-json:{}",
        input.key
    ));
    crate::invoice_repository::claim_rules::check(db, &job, &person, &request, false).await?;
    crate::invoice_repository::orders::begin(db).await?;
    let claim: String =
        sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_PLAN_CAT_CLAIMS)
            .bind(&job)
            .bind(&person)
            .bind(&request)
            .bind(terms)
            .bind(version)
            .fetch_one(&mut *db)
            .await?;
    crate::invoice_repository::assignment_snapshot::capture(db, &claim).await?;
    crate::invoice_repository::claim_rules::clear(db).await?;
    crate::invoice_repository::orders::recorded::defer(db, &claim).await?;
    let sessions = crate::invoice_repository::projection_dao::plan_cat_slots()
        .record_all(&mut *db)
        .await?;
    crate::invoice_repository::slot_write::Target::Recorded
        .write(db, &claim, &person, sessions)
        .await?;
    crate::invoice_repository::authoring::publish_run(db, run).await?;
    use crate::invoice_repository::schedule_webhooks as webhooks;
    let notice = webhooks::visibility(r.try_get("published")?, false, true, false);
    webhooks::arm(db, webhooks::Write::Run).await?;
    let published = sqlx::query(
        crate::invoice_repository::taxonomy::arm(
            db,
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_PLAN_CAT_RUNS,
        )
        .await?,
    )
    .bind(run)
    .execute(&mut *db)
    .await?;
    crate::invoice_repository::taxonomy::publication(
        db,
        run,
        matches!(notice, Some(webhooks::Notice::Publish)) && published.rows_affected() == 1,
    )
    .await?;
    webhooks::finish_one(db, run, notice.filter(|_| published.rows_affected() == 1)).await?;
    crate::invoice_repository::authoring::clear(db).await?;
    crate::invoice_repository::journal_dao::plan_cat_record_audit(
        &mut *db,
        &claim,
        &(json!({"job_id":job,"course_run_id":run,"lecturer_id":person}).to_string()),
    )
    .await?;
    if direct {
        clear(db).await?
    }
    Ok(job)
}
