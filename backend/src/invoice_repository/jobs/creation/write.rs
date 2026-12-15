use super::*;
use crate::invoice_repository::{orders, publication};

/// One transaction writes the course calendar, vacancy, private pricing,
/// optional preset and receipts. Only net figures may enter public.jobs.
impl Plan {
    pub(super) async fn save(
        &self,
        db: &mut PgConnection,
        run: &str,
        per_position: bool,
        preset: Option<(Value, Value)>,
    ) -> Result<String> {
        let f = &self.source;
        let net = self.model == Model::Net;
        let s = |field: &str| f[field].as_str().ok_or(BAD);
        if !self.topics.is_empty() {
            let known = sqlx::query_scalar::<_, String>(
                "select id::text from private.create_job_known where id=any($1::text[]::uuid[])",
            )
            .bind(&self.topics)
            .fetch_all(&mut *db)
            .await?;
            if known.len() != self.topics.len() {
                return Err(BAD);
            }
        }
        crate::invoice_repository::period::arm_stored_zone(db, s("time_zone")?).await?;
        publication::arm(db).await?;
        let key: String = sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_CREATE_JOB_JOBS,
        )
        .bind(run)
        .bind(s("title")?)
        .bind(s("description")?)
        .bind(s("customer_name")?)
        .bind(s("delivery_type")?)
        .bind(s("location")?)
        .bind(s("time_zone")?)
        .bind(if net {
            self.price["amount"].to_string()
        } else {
            "0".into()
        })
        .bind(self.price["currency"].as_str().ok_or(BAD)?)
        .bind(self.price["rate_unit"].as_str().ok_or(BAD)?)
        .bind(if net {
            self.price["total_amount"].to_string()
        } else {
            "0".into()
        })
        .bind(&self.terms)
        .bind(self.contract)
        .bind(self.deadline.map(utc))
        .bind(if per_position {
            "per_position"
        } else {
            "single_position"
        })
        .bind(self.model == Model::Internal)
        .fetch_one(&mut *db)
        .await?;
        let n = sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_CREATED_CREATE_JOB_SESSIONS,
        )
        .bind(&key)
        .bind(run)
        .execute(&mut *db)
        .await?;
        if n.rows_affected() != self.sessions.len() as u64 {
            return Err(STALE);
        }
        if !self.topics.is_empty() {
            sqlx::query(
                crate::invoice_repository::taxonomy::topics(
                    db,
                    &self.topics,
                    crate::invoice_repository::taxonomy::sql::CREATE_JOB,
                )
                .await?,
            )
            .bind(&key)
            .bind(&self.topics)
            .execute(&mut *db)
            .await?;
        }
        if self.model == Model::Gross {
            pricing::configure(db, &key, &self.price, &self.percent).await?;
        }
        if let Some((origin, config)) = preset {
            let version: i32 = sqlx::query_scalar(
                "select terms_version from private.create_job_jobs where id=$1::text::uuid",
            )
            .bind(&key)
            .fetch_one(&mut *db)
            .await?;
            pricing::apply_preset(db, &key, version, config).await?;
            let saved=sqlx::query("update private.create_job_sources set training_creation_preset=$1::text::jsonb where job_id=$2::text::uuid").bind(origin.to_string()).bind(&key).execute(&mut *db).await?;
            if saved.rows_affected() != 1 {
                return Err(STALE);
            }
        }
        if self
            .sessions
            .first()
            .ok_or(BAD)?
            .0
            .parse::<Timestamp>()
            .map_err(|_| BAD)?
            <= Timestamp::now()
        {
            return Err(STALE);
        }
        let revision: i32 = sqlx::query_scalar(
            "select lifecycle_version from private.create_job_jobs where id=$1::text::uuid",
        )
        .bind(&key)
        .fetch_one(&mut *db)
        .await?;
        sqlx::query("select set_config('luminovia.offer_revision','rust-v1',true)")
            .execute(&mut *db)
            .await?;
        crate::invoice_repository::authoring::offer(db, &key, &self.status).await?;
        let saved = sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_CREATE_JOB_JOBS,
        )
        .bind(&self.status)
        .bind(revision.checked_add(1).ok_or(STALE)?)
        .bind(&key)
        .execute(&mut *db)
        .await?;
        crate::invoice_repository::authoring::clear(db).await?;
        if saved.rows_affected() != 1 {
            return Err(STALE);
        }
        publication::finish(db, &key, self.status == "published", true).await?;
        Ok(key)
    }

    pub(super) async fn receipt(
        &self,
        db: &mut PgConnection,
        actor: &Access,
        client: &str,
        job: &str,
        options: Value,
        linked: bool,
    ) -> Result<()> {
        let f = &self.source;
        let max = if actor.staff && actor.course { 120 } else { 20 };
        let since = Timestamp::now()
            .checked_sub(jiff::SignedDuration::from_secs(3600))
            .map_err(|_| INVALID)?;
        if crate::invoice_repository::quota::reached(db, sqlx::query("select 1 from private.create_job_requests where created_at>$1::text::timestamptz limit 1 offset $2").bind(utc(since)), max).await?{return Err(ReadError::TooLarge)}
        let mut payload = json!({"title":f["title"],"description":f["description"],"delivery_type":f["delivery_type"],"location":f["location"],"time_zone":f["time_zone"],
 "sessions":self.sessions.iter().map(|(a,b)|json!({"starts_at":a,"ends_at":b})).collect::<Vec<_>>(),"topic_ids":self.topics,
 "gross_amount":self.price["gross_amount"],"gross_total_amount":self.price["gross_total_amount"],"currency":self.price["currency"],"rate_unit":self.price["rate_unit"]});
        if self.model == Model::Internal {
            payload["own_lecturers_only"] = json!(true);
        }
        let publication = if linked {
            None
        } else {
            let mut data = json!({"terms":self.terms,"requires_contract":self.contract,"platform_percent":self.percent});
            for name in [DAILY, FIXED] {
                if let Some(value) = self.price.get(name) {
                    data[name] = value.clone();
                }
            }
            // Preserve microseconds at the numeric boundary, including dates before 1970.
            let token = self.deadline.map(epoch).unwrap_or_else(|| "null".into());
            let mut encoded = data.to_string();
            encoded.pop();
            Some(format!(r#"{encoded},"claim_deadline_epoch":{token}}}"#))
        };
        orders::begin(db).await?;
        let key: String = sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_CREATE_JOB_REQUESTS,
        )
        .bind(client)
        .bind(f["organisation_id"].as_str().ok_or(BAD)?)
        .bind(payload.to_string())
        .bind(options.to_string())
        .fetch_one(&mut *db)
        .await?;
        orders::revision(db, &key, &payload, None).await?;
        orders::begin(db).await?;
        audit(db, &key, "client.request_submitted", json!({})).await?;
        let changed = sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_CREATE_JOB_REQUESTS,
        )
        .bind(&key)
        .bind(job)
        .bind(self.percent.as_number().map(ToString::to_string))
        .bind(publication)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(STALE);
        }
        orders::revision(db, &key, &payload, Some(job)).await?;
        if !linked {
            audit(db, &key, "client.request_published", json!({})).await?;
        }
        Ok(())
    }
}
