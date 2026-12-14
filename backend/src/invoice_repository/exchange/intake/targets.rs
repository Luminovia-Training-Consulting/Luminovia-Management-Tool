use super::super::{Batch, Review};
use super::{
    CHANGED, ExistingJobStatus, ExistingTarget, Failure, Import, MATCH, PgConnection, Result, Row,
    Schedule, Value, id, json, stamp, title,
};
use crate::invoice_repository::records::cents;
use std::collections::BTreeSet;

pub(super) struct Target {
    pub template: String,
    pub run: String,
    pub job: String,
}
impl Target {
    pub fn response(&self) -> Value {
        json!({"template_id":self.template,"course_run_id":self.run,"job_id":self.job,"published":true})
    }
}
async fn slots(db: &mut PgConnection, key: &str, kind: &str) -> Result<Schedule> {
    let sql = match kind {
        "run" => {
            "select starts_at::text,ends_at::text from private.import_sessions where course_run_id=$1::text::uuid order by starts_at,ends_at limit 61"
        }
        "job" => {
            "select starts_at::text,ends_at::text from private.import_slots where job_id=$1::text::uuid order by starts_at,ends_at limit 61"
        }
        "claim" => {
            "select starts_at::text,ends_at::text from private.import_assignments where claim_id=$1::text::uuid order by starts_at,ends_at limit 61"
        }
        _ => return Err(MATCH),
    };
    sqlx::query_as::<_, (String, String)>(sql)
        .bind(key)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|(a, b)| Ok((stamp(&a)?.as_microsecond(), stamp(&b)?.as_microsecond())))
        .collect()
}
impl Import {
    pub(super) async fn receipt(&self, db: &mut PgConnection) -> Result<Option<Value>> {
        let row=sqlx::query("select q.request_digest,q.template_id::text,q.course_run_id::text,q.job_id::text,q.published,
            t.id is not null as template_present,r.id is not null as run_present,j.id is not null as job_present,
            j.course_run_id::text as linked_run,r.template_id::text as linked_template,r.organisation_id::text
            from private.import_receipts q
            left join private.exchange_templates t on t.id=q.template_id
            left join private.import_runs r on r.id=q.course_run_id
            left join private.import_jobs j on j.id=q.job_id where q.request_id=$1::text::uuid")
            .bind(&self.request).fetch_optional(db).await?;
        let Some(row) = row else { return Ok(None) };
        if !self
            .digest
            .matches(row.try_get::<&[u8], _>("request_digest")?)
            || !row.try_get::<bool, _>("published")?
        {
            return Err(CHANGED);
        }
        let run = row.try_get::<bool, _>("run_present")?;
        let job = row.try_get::<bool, _>("job_present")?;
        if !run && !job {
            return Err(Failure::Gone);
        }
        if !run || !job || !row.try_get::<bool, _>("template_present")? {
            return Err(Failure::Conflict("course_json_targets_partial"));
        }
        let target = Target {
            template: row.try_get("template_id")?,
            run: row.try_get("course_run_id")?,
            job: row.try_get("job_id")?,
        };
        if row.try_get::<&str, _>("linked_template")? != target.template
            || row.try_get::<&str, _>("linked_run")? != target.run
            || row.try_get::<&str, _>("organisation_id")? != self.company
        {
            return Err(CHANGED);
        }
        Ok(Some(target.response()))
    }
    pub(super) async fn candidate(
        &self,
        db: &mut PgConnection,
        teacher: &str,
    ) -> Result<Option<Target>> {
        if self.copy == Some(true) {
            return Ok(None);
        }
        let selected = if let Some(job) = self.data.offer.existing_job_id.as_deref() {
            id(job)?
        } else {
            let mut review=Review::new(Batch{p_items:[("course_run",&*self.data.course.title),("job",self.data.job_title())]
                .map(|(kind,label)|json!({"key":kind,"kind":kind,"organisation_id":self.company,"title":label,"sessions":self.data.run.sessions})).to_vec()},
                true,true,&BTreeSet::new())?;
            review.match_kind(db, "course_run").await?;
            review.match_kind(db, "job").await?;
            let runs = &review.results["course_run"];
            let jobs = &review.results["job"];
            if jobs.is_empty() && runs.is_empty() {
                return Ok(None);
            }
            // The preview is capped. Never infer uniqueness from a truncated set.
            if jobs.len() >= 8 || runs.len() >= 8 || jobs.is_empty() || runs.is_empty() {
                return Err(MATCH);
            }
            let ids = jobs
                .iter()
                .filter_map(|v| v["id"].as_str())
                .collect::<Vec<_>>();
            let matches = sqlx::query_scalar::<_, String>(
                "select job_id::text from private.import_claims where status='confirmed'
                and lecturer_id=$1::text::uuid and job_id=any($2::text[]::uuid[]) limit 2",
            )
            .bind(teacher)
            .bind(ids)
            .fetch_all(&mut *db)
            .await?;
            let [matched] = matches.as_slice() else {
                return Err(MATCH);
            };
            matched.clone()
        };
        let row=sqlx::query("select j.course_run_id::text,r.template_id::text,t.title,j.title as job_title
            from private.import_jobs j join private.import_runs r on r.id=j.course_run_id
            join private.exchange_templates t on t.id=r.template_id
            join private.exchange_jobs a on a.id=j.id and a.organisation_id=r.organisation_id
            where j.id=$1::text::uuid and r.organisation_id=$2::text::uuid and r.archived_at is null")
            .bind(&selected).bind(&self.company).fetch_optional(&mut *db).await?.ok_or(MATCH)?;
        let run: String = row.try_get("course_run_id")?;
        if title(row.try_get("title")?) != title(&self.data.course.title)
            || title(row.try_get("job_title")?) != title(self.data.job_title())
            || slots(db, &run, "run").await? != self.slots
            || slots(db, &selected, "job").await? != self.slots
        {
            return Err(MATCH);
        }
        Ok(Some(Target {
            template: row.try_get("template_id")?,
            run,
            job: selected,
        }))
    }
    pub(super) async fn confirmed(
        &self,
        db: &mut PgConnection,
        target: &Target,
        teacher: &str,
    ) -> Result<bool> {
        let claims=sqlx::query("select id::text,lecturer_id::text,total_amount::text,currency from private.import_claims
            where job_id=$1::text::uuid and status='confirmed' limit 2")
            .bind(&target.job).fetch_all(&mut *db).await?;
        if claims.is_empty() {
            return Ok(false);
        }
        let [row] = claims.as_slice() else {
            return Err(MATCH);
        };
        if row.try_get::<&str, _>("lecturer_id")? != teacher
            || row.try_get::<&str, _>("currency")? != "EUR"
            || cents(row.try_get("total_amount")?)? != 0
            || slots(db, row.try_get("id")?, "claim").await? != self.slots
        {
            return Err(MATCH);
        }
        Ok(true)
    }

    pub(super) async fn existing(
        &self,
        db: &mut PgConnection,
        target: &Target,
        teacher: &str,
        now: i64,
    ) -> Result<ExistingTarget> {
        let row=sqlx::query("select status,claim_deadline::text from private.import_jobs where id=$1::text::uuid for update")
            .bind(&target.job).fetch_optional(&mut *db).await?.ok_or(MATCH)?;
        let confirmed = self.confirmed(db, target, teacher).await?;
        let selected = self.data.offer.assignee.account_id.is_some();
        let future = self.slots[0].0 > now;
        let status = match row.try_get::<&str, _>("status")? {
            "filled" if confirmed => ExistingJobStatus::Filled,
            "published"
                if !confirmed
                    && future
                    && selected
                    && self.data.offer.existing_job_id.is_some()
                    && self.data.offer.publication == super::rules::Publication::Published =>
            {
                if row
                    .try_get::<Option<&str>, _>("claim_deadline")?
                    .map(stamp)
                    .transpose()?
                    .is_some_and(|t| t.as_microsecond() <= now)
                {
                    return Err(MATCH);
                }
                let contract = self.eligible(db, teacher, Some(&target.job), now).await?;
                self.assign(db, target, teacher, contract.as_deref(), true)
                    .await?;
                ExistingJobStatus::Published
            }
            _ => return Err(MATCH),
        };
        // Projection and candidate checks above prove these properties.
        // Re-read the actual assignment after the mutation before pricing.
        let assigned = confirmed || self.confirmed(db, target, teacher).await?;
        Ok(ExistingTarget {
            internal_company_job: true,
            can_read_job: true,
            currency_eur: true,
            status,
            run_organisation_matches: true,
            run_not_archived: true,
            template_title_matches_trimmed_case_insensitive: true,
            job_title_matches_trimmed_case_insensitive: true,
            confirmed_claim_for_assignee: confirmed,
            claim_total_is_zero: confirmed,
            no_other_confirmed_claim: true,
            unreleased_schedule_exactly_matches: confirmed,
            ordinarily_assignable: !confirmed,
            quote_is_present: true,
            no_confirmed_claim_exists: !confirmed,
            capacity_is_one: true,
            total_amount_is_zero: true,
            assignee_account_id_present: selected,
            no_started_session: future,
            assignment_confirmed: assigned,
            assigned_claim_total_is_zero: assigned,
            no_other_assigned_claim: assigned,
            assigned_schedule_exactly_matches: assigned,
        })
    }
}
