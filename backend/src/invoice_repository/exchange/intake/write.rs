use super::{
    BAD, Failure, Import, MATCH, PgConnection, Result, Row, Value, eligibility::instant, json,
    package::Topic, rules::Publication, targets::Target, time,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(super) async fn audit(
    db: &mut PgConnection,
    action: &str,
    resource: &str,
    details: Value,
) -> Result<()> {
    sqlx::query(crate::admin_activity::IMPORT_AUDIT)
        .bind(action)
        .bind(resource)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
async fn topics(
    db: &mut PgConnection,
    courses: &[Topic],
    offers: Option<&[Topic]>,
) -> Result<(Vec<String>, Vec<String>)> {
    if courses.is_empty() && offers.is_none_or(|ts| ts.is_empty()) {
        return Ok((vec![], vec![]));
    }
    let kinds = courses
        .iter()
        .chain(offers.unwrap_or_default())
        .map(|t| t.kind.trim())
        .collect::<BTreeSet<_>>();
    let rows = sqlx::query_as::<_, (String, String, String, String)>(
        "select id::text,kind,label_de,label_en from private.import_topics
        where kind=any($1::text[]) limit 50001",
    )
    .bind(kinds.into_iter().collect::<Vec<_>>())
    .fetch_all(db)
    .await?;
    if rows.len() > 50000 {
        return Err(BAD);
    }
    let mut ids = BTreeMap::new();
    for (id, kind, de, en) in rows {
        ids.entry((kind, de, en))
            .and_modify(|v| *v = None)
            .or_insert(Some(id));
    }
    const UNMATCHED: Failure = Failure::Invalid("course_json_offer_topics_unresolved");
    let resolve = |list: &[Topic]| -> Result<Vec<String>> {
        let mut keys = BTreeSet::new();
        for t in list {
            let key = (
                t.kind.trim().to_owned(),
                t.label_de.trim().to_owned(),
                t.label_en.trim().to_owned(),
            );
            let found = ids.get(&key).and_then(Option::as_ref).ok_or(UNMATCHED)?;
            if !keys.insert(found.clone()) {
                return Err(UNMATCHED);
            }
        }
        Ok(keys.into_iter().collect())
    };
    Ok((resolve(courses)?, resolve(offers.unwrap_or(courses))?))
}

impl Import {
    pub(super) async fn create(
        &self,
        db: &mut PgConnection,
        company: &str,
        teacher: &str,
        now: i64,
    ) -> Result<Target> {
        let (course, run, offer) = (&self.data.course, &self.data.run, &self.data.offer);
        let first = self.slots[0].0;
        match offer.publication {
            Publication::Recorded if first > now => {
                return Err(Failure::Invalid("course_json_recorded_schedule_invalid"));
            }
            Publication::Published if first <= now => {
                return Err(Failure::Invalid("course_json_offer_schedule_invalid"));
            }
            _ => {}
        }
        if let Some(deadline) = &offer.claim_deadline {
            let at = time(deadline)?;
            if at <= now || at > first {
                return Err(Failure::Invalid("course_json_offer_deadline_invalid"));
            }
        }
        let contract = self.eligible(db, teacher, None, now).await?;
        let (course_topics, job_topics) =
            topics(db, &course.topics, offer.topics.as_deref()).await?;
        let template: String = sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_IMPORT_TEMPLATES,
        )
        .bind(course.title.trim())
        .bind(&course.description)
        .bind(&course.syllabus)
        .bind(&course.prerequisites)
        .bind(&self.company)
        .bind(course.exam_required)
        .fetch_one(&mut *db)
        .await?;
        if !course_topics.is_empty() {
            sqlx::query(
                crate::invoice_repository::taxonomy::topics(
                    db,
                    &course_topics,
                    crate::invoice_repository::taxonomy::sql::IMPORT_TEMPLATE,
                )
                .await?,
            )
            .bind(&template)
            .bind(course_topics)
            .execute(&mut *db)
            .await?;
        }
        if let Some(b) = &course.planning_budget {
            sqlx::query("insert into private.import_budget(template_id,amount,currency,rate_unit) values($1::text::uuid,$2::text::numeric,$3,$4)")
                .bind(&template).bind(b.amount.to_string()).bind(&b.currency).bind(b.rate_unit.as_deref().unwrap_or("fixed_total"))
                .execute(&mut *db).await?;
        }
        audit(
            db,
            "course.template.saved",
            &template,
            json!({"created":true}),
        )
        .await?;
        let origin =
            crate::invoice_repository::job_effects::origin(db, Some(&self.company)).await?;
        crate::invoice_repository::period::arm_zone(db, &run.time_zone).await?;
        let run_id: String = sqlx::query_scalar(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::REVIEWED_CREATED_IMPORT_RUNS,
            )
            .await?,
        )
        .bind(&template)
        .bind(&self.company)
        .bind(&run.time_zone)
        .bind(&run.delivery_type)
        .bind(&run.venue)
        .bind(run.teaching_language.as_deref())
        .bind(origin)
        .fetch_one(&mut *db)
        .await?;
        crate::invoice_repository::taxonomy::owners(db, &[&run_id]).await?;
        crate::invoice_repository::job_effects::inserted(db).await?;
        let starts = self
            .slots
            .iter()
            .map(|s| instant(s.0))
            .collect::<Result<Vec<_>>>()?;
        let ends = self
            .slots
            .iter()
            .map(|s| instant(s.1))
            .collect::<Result<Vec<_>>>()?;
        sqlx::query(crate::invoice_repository::business_activity::CREATED_IMPORT_SESSIONS)
            .bind(&run_id)
            .bind(starts)
            .bind(ends)
            .execute(&mut *db)
            .await?;
        self.delivery(db, &run_id).await?;
        if run.exam_required.unwrap_or(course.exam_required) {
            sqlx::query(crate::invoice_repository::business_activity::CREATED_IMPORT_EXAMS)
                .bind(&run_id)
                .execute(&mut *db)
                .await?;
        }
        audit(
            db,
            "course.run.saved",
            &run_id,
            json!({"created":true,"session_count":self.slots.len()}),
        )
        .await?;
        // Never expose an already assigned internal job as a marketplace vacancy.
        let job: String =
            sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_IMPORT_JOBS)
                .bind(&run_id)
                .bind(self.data.job_title())
                .bind(offer.description.as_ref().unwrap_or(&course.description))
                .bind(company)
                .bind(&run.delivery_type)
                .bind(offer.location.as_ref().unwrap_or(&run.venue))
                .bind(&run.time_zone)
                .bind(
                    offer
                        .terms
                        .as_deref()
                        .unwrap_or("Accepted lecturer assignment terms.")
                        .trim(),
                )
                .bind(offer.claim_deadline.as_deref())
                .fetch_one(&mut *db)
                .await?;
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_CREATED_IMPORT_SLOTS)
            .bind(&job)
            .bind(&run_id)
            .execute(&mut *db)
            .await?;
        if !job_topics.is_empty() {
            sqlx::query(
                crate::invoice_repository::taxonomy::topics(
                    db,
                    &job_topics,
                    crate::invoice_repository::taxonomy::sql::IMPORT_JOB,
                )
                .await?,
            )
            .bind(&job)
            .bind(job_topics)
            .execute(&mut *db)
            .await?;
        }
        let target = Target {
            run: run_id,
            template,
            job,
        };
        self.attach(db, &target).await?;
        self.assign(db, &target, teacher, contract.as_deref(), false)
            .await?;
        if !self.confirmed(db, &target, teacher).await? {
            return Err(MATCH);
        }
        Ok(target)
    }

    pub(super) async fn assign(
        &self,
        db: &mut PgConnection,
        target: &Target,
        teacher: &str,
        contract: Option<&str>,
        existing: bool,
    ) -> Result<()> {
        let direct = self.data.offer.assignee.account_id.is_some();
        if direct {
            sqlx::query(
                "insert into private.import_staffing(transaction_id,course_run_id,lecturer_id)
                values(pg_current_xact_id(),$1::text::uuid,$2::text::uuid)",
            )
            .bind(&target.run)
            .bind(teacher)
            .execute(&mut *db)
            .await?;
        }
        let seed = Sha256::new()
            .chain_update(b"internal-assignment")
            .chain_update(&self.request)
            .chain_update(&target.job)
            .finalize();
        let key = seed
            .iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        crate::invoice_repository::claim_rules::check(db, &target.job, teacher, &key, false)
            .await?;
        crate::invoice_repository::orders::begin(db).await?;
        let claim =
            sqlx::query(crate::invoice_repository::business_activity::CREATED_IMPORT_CLAIMS)
                .bind(teacher)
                .bind(key)
                .bind(contract)
                .bind(&target.job)
                .fetch_one(&mut *db)
                .await?;
        let claim: &str = claim.try_get("id")?;
        crate::invoice_repository::assignment_snapshot::capture(db, claim).await?;
        crate::invoice_repository::claim_rules::clear(db).await?;
        crate::invoice_repository::orders::confirmed(db, claim).await?;
        let sessions=sqlx::query_as("select starts_at::text,ends_at::text from private.import_slots where job_id=$1::text::uuid limit 50001").bind(&target.job).fetch_all(&mut *db).await?;
        crate::invoice_repository::slot_write::Target::Import
            .write(db, claim, teacher, sessions)
            .await?;
        if existing {
            let updated = sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_IMPORT_JOBS,
            )
            .bind(&target.job)
            .execute(&mut *db)
            .await?;
            if updated.rows_affected() != 1 {
                return Err(MATCH);
            }
        }
        crate::invoice_repository::authoring::publish_run(db, &target.run).await?;
        use crate::invoice_repository::schedule_webhooks as webhooks;
        let archived: bool = sqlx::query_scalar("select archived_at is not null from private.import_runs where id=$1::text::uuid for update")
             .bind(&target.run).fetch_one(&mut *db).await?;
        webhooks::arm(db, webhooks::Write::Run).await?;
        let published = sqlx::query(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_IMPORT_RUNS,
            )
            .await?,
        )
        .bind(&target.run)
        .execute(&mut *db)
        .await?;
        crate::invoice_repository::taxonomy::publication(
            db,
            &target.run,
            !archived && published.rows_affected() == 1,
        )
        .await?;
        let notice = webhooks::visibility(false, archived, true, archived);
        webhooks::finish_one(
            db,
            &target.run,
            notice.filter(|_| published.rows_affected() == 1),
        )
        .await?;
        crate::invoice_repository::authoring::clear(db).await?;
        audit(
            db,
            if self.data.offer.publication == Publication::Recorded {
                "course.json.staffing_recorded"
            } else {
                "job.assigned"
            },
            claim,
            json!({"job_id":target.job,"course_run_id":target.run,"lecturer_id":teacher}),
        )
        .await?;
        if direct {
            sqlx::query("delete from private.import_staffing where course_run_id=$1::text::uuid and lecturer_id=$2::text::uuid")
                .bind(&target.run).bind(teacher).execute(&mut *db).await?;
        }
        Ok(())
    }
}
