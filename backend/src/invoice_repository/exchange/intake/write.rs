#[path = "staffing_dao.rs"]
mod staffing_dao;
use super::{
    Failure, Import, MATCH, PgConnection, Result, Value, eligibility::instant, json,
    package::Topic, rules::Publication, targets::Target, time,
};
use sha2::{Digest, Sha256};

mod wire_read_dao;

pub use wire_read_dao::import_template_activity_hooks;

pub(super) async fn audit(
    db: &mut PgConnection,
    action: &str,
    resource: &str,
    details: Value,
) -> Result<()> {
    crate::invoice_repository::journal_dao::IMPORT_AUDIT
        .record(db, action, resource, &details)
        .await?;
    Ok(())
}
async fn topics(
    db: &mut PgConnection,
    courses: &[Topic],
    offers: Option<&[Topic]>,
) -> Result<(Vec<String>, Vec<String>)> {
    async fn resolve(db: &mut PgConnection, list: &[Topic]) -> Result<Vec<String>> {
        use crate::invoice_repository::import_orders::package::{TopicScope, resolve_topics};
        let labels = list
            .iter()
            .map(|t| (t.kind.trim(), t.label_de.trim(), t.label_en.trim()))
            .collect();
        let mut ids = resolve_topics(db, TopicScope::Priced, labels)
            .await
            .map_err(Failure::topics)?;
        ids.sort_unstable();
        Ok(ids)
    }
    let course = resolve(db, courses).await?;
    let offer = match offers {
        Some(list) => resolve(db, list).await?,
        None => course.clone(),
    };
    Ok((course, offer))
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
        let template = wire_read_dao::create_template(
            db,
            course.title.trim(),
            &course.description,
            &course.syllabus,
            &course.prerequisites,
            &self.company,
            course.exam_required,
        )
        .await?;
        use crate::invoice_repository::ImportTopics;
        ImportTopics::Template
            .assign(db, &template, course_topics)
            .await?;
        if let Some(b) = &course.planning_budget {
            wire_read_dao::budget(
                db,
                &template,
                b.amount.to_string(),
                &b.currency,
                b.rate_unit.as_deref().unwrap_or("fixed_total"),
            )
            .await?;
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
        use crate::invoice_repository::intake_dao;
        let run_id = intake_dao::create_run(
            db,
            intake_dao::Run {
                template: &template,
                company: &self.company,
                zone: &run.time_zone,
                delivery: &run.delivery_type,
                venue: &run.venue,
                language: run.teaching_language.as_deref(),
                origin,
            },
        )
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
        wire_read_dao::create_sessions(db, &run_id, starts, ends).await?;
        self.delivery(db, &run_id).await?;
        if run.exam_required.unwrap_or(course.exam_required) {
            wire_read_dao::require_exam(db, &run_id).await?;
        }
        audit(
            db,
            "course.run.saved",
            &run_id,
            json!({"created":true,"session_count":self.slots.len()}),
        )
        .await?;
        // Never expose an already assigned internal job as a marketplace vacancy.
        let job = wire_read_dao::create_job(
            db,
            wire_read_dao::Assignment {
                run: &run_id,
                title: self.data.job_title(),
                description: offer.description.as_ref().unwrap_or(&course.description),
                company,
                delivery: &run.delivery_type,
                location: offer.location.as_ref().unwrap_or(&run.venue),
                zone: &run.time_zone,
                terms: offer
                    .terms
                    .as_deref()
                    .unwrap_or("Accepted lecturer assignment terms.")
                    .trim(),
                deadline: offer.claim_deadline.as_deref(),
            },
        )
        .await?;
        crate::invoice_repository::slot_write::JobSlots::Import
            .create(db, &job, &run_id)
            .await?;
        ImportTopics::Job.assign(db, &job, job_topics).await?;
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
            staffing_dao::insert(db, &target.run, teacher).await?;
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
        let saved =
            crate::invoice_repository::intake_dao::assign(db, &target.job, teacher, &key, contract)
                .await?;
        let claim = saved.as_str();
        crate::invoice_repository::assignment_snapshot::capture(db, claim).await?;
        crate::invoice_repository::claim_rules::clear(db).await?;
        crate::invoice_repository::orders::confirmed(db, claim).await?;
        let sessions =
            crate::invoice_repository::projection_dao::import_slots_for_job_id(&target.job)
                .record_all(&mut *db)
                .await?;
        crate::invoice_repository::slot_write::Target::Import
            .write(db, claim, teacher, sessions)
            .await?;
        if existing {
            let updated = super::filled_job_dao::fill(db, &target.job).await?;
            if updated != 1 {
                return Err(MATCH);
            }
        }
        crate::invoice_repository::authoring::publish_run(db, &target.run).await?;
        use crate::invoice_repository::schedule_webhooks as webhooks;
        let archived: bool =
            crate::invoice_repository::projection_dao::import_runs_for_id(&target.run)
                .scalar_one(&mut *db)
                .await?;
        webhooks::arm(db, webhooks::Write::Run).await?;
        let published = crate::invoice_repository::intake_dao::publish_run(db, &target.run).await?;
        crate::invoice_repository::taxonomy::publication(
            db,
            &target.run,
            !archived && published == 1,
        )
        .await?;
        let notice = webhooks::visibility(false, archived, true, archived);
        webhooks::finish_one(db, &target.run, notice.filter(|_| published == 1)).await?;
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
            staffing_dao::delete(db, &target.run, teacher).await?;
        }
        Ok(())
    }
}
