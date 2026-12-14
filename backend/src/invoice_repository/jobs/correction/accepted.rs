use super::*;
use calendar::Calendar;

struct Amendment {
    original: Value,
    accepted: Value,
    version: i32,
    scope: Option<&'static str>,
    hash: String,
}
fn numeric(v: i64) -> String {
    format!("{}.{:02}", v / 100, v % 100)
}
impl Snapshot {
    pub(super) async fn accepted(
        &self,
        db: &mut PgConnection,
        changes: &Patch,
        reason: &str,
    ) -> Result<(Option<&'static str>, String)> {
        let c = &self.claims[0];
        for k in changes.keys() {
            if !matches!(
                k.as_str(),
                "title"
                    | "description"
                    | "amount"
                    | "total_amount"
                    | "rate_unit"
                    | "terms"
                    | "location"
                    | "sessions"
                    | "claim_deadline"
            ) {
                return Err(BAD);
            }
        }
        if flag(c, "invoiced")?
            || flag(c, "under_review")?
            || flag(c, "billed")?
            || flag(c, "reserved")?
        {
            return Err(BAD);
        }
        let dates = Calendar::load(db, self, c, changes).await?;
        let readiness = if self
            .job
            .try_get::<Option<&str>, _>("course_run_id")?
            .is_none()
        {
            Value::Null
        } else {
            let (version, url) = sqlx::query_as::<_, (i32, String)>(
                "select version,meeting_url from private.correct_readiness for update",
            )
            .fetch_optional(&mut *db)
            .await?
            .unwrap_or_default();
            json!({"version":version,"meeting_url":url})
        };
        let change = self.propose(c, changes, &dates, readiness)?;
        let (request, amendment) = change.record(db, c, reason).await?;
        dates.apply(db, self, c, &request, &amendment).await?;
        change.update(db, &self.job, c, &request).await?;
        finish(db, &request, reason, &change).await?;
        Ok((change.scope, amendment))
    }
    fn propose(
        &self,
        c: &PgRow,
        changes: &Patch,
        dates: &Calendar,
        readiness: Value,
    ) -> Result<Amendment> {
        let j = &self.job;
        let version = c.try_get::<Option<i32>, _>("version")?.unwrap_or_default();
        let prior = c
            .try_get::<Option<&str>, _>("accepted")?
            .map(serde_json::from_str::<Value>)
            .transpose()
            .map_err(|_| INVALID)?;
        let mut source = json!({"claim_id":text(c,"id")?,"job_id":text(j,"id")?,"course_run_id":j.try_get::<Option<&str>,_>("course_run_id")?,
 "lecturer_id":text(c,"lecturer_id")?,"scope":text(j,"description")?,"currency":text(c,"currency")?,"cancel":false,
 "sessions":dates.original.iter().map(|s|json!({"starts_at":s["starts_at"],"ends_at":s["ends_at"]})).collect::<Vec<_>>()});
        for field in ["title", "location", "delivery_type", "time_zone"] {
            source[field] = json!(text(j, field)?);
        }
        for field in ["amount", "total_amount", "rate_unit", "terms"] {
            source[field] = if let Some(row) = &prior {
                row[field].clone()
            } else if matches!(field, "amount" | "total_amount") {
                cash(c, field)?
            } else {
                json!(text(c, field)?)
            };
        }
        let mut proposal = source.clone();
        proposal["sessions"] = Value::Array(dates.target.clone());
        for (k, v) in changes {
            if k == "sessions" || k == "claim_deadline" {
                continue;
            }
            let field = if k == "description" { "scope" } else { k };
            proposal[field] = v.clone();
        }
        let title = proposal["title"].as_str().ok_or(BAD)?.trim();
        if !(1..=200).contains(&title.chars().count()) {
            return Err(BAD);
        }
        proposal["title"] = json!(title);
        for (field, max) in [("terms", 12000), ("scope", 12000), ("location", 500)] {
            if proposal[field].as_str().ok_or(BAD)?.chars().count() > max {
                return Err(BAD);
            }
        }
        if source["delivery_type"] == "online"
            && proposal["location"] != source["location"]
            && !secure_url(proposal["location"].as_str().ok_or(BAD)?)
        {
            return Err(BAD);
        }
        let unit = proposal["rate_unit"].as_str().ok_or(BAD)?;
        let rate = integer(&proposal["amount"])?;
        let total = integer(&proposal["total_amount"])?;
        if !matches!(
            unit,
            "fixed_total" | "per_day" | "per_hour" | "per_teaching_unit"
        ) || unit == "fixed_total" && rate != total
        {
            return Err(BAD);
        }
        let changed = rate != integer(&source["amount"])?
            || total != integer(&source["total_amount"])?
            || proposal["rate_unit"] != source["rate_unit"];
        let scope = if changed {
            if flag(j, "company_internal")? || rate == 0 || total == 0 {
                return Err(BAD);
            }
            if flag(c, "ledger")? {
                if !flag(j, "gross")? && !self.scoped()? {
                    return Err(DENIED);
                }
                if proposal["currency"] != text(c, "ledger_currency")?
                    || proposal["rate_unit"] != source["rate_unit"]
                    || rate > cents(text(c, "gross_amount")?)?
                    || total > cents(text(c, "gross_total_amount")?)?
                {
                    return Err(BAD);
                }
                Some(if flag(j, "gross")? { "gross" } else { "net" })
            } else {
                if !flag(j, "finance")? {
                    return Err(DENIED);
                }
                Some("net")
            }
        } else {
            None
        };
        source["job_version"] = json!(j.try_get::<i32, _>("lifecycle_version")?);
        source["claim_status"] = json!("confirmed");
        source["readiness"] = readiness;
        source["amendment_version"] = json!(version);
        source["session_evidence"] = json!(dates.original);
        source["offer_sessions"] = json!(dates.offers);
        let hash = fingerprint(&canonical(&source));
        source["claim_deadline"] = json!(
            j.try_get::<Option<&str>, _>("claim_deadline")?
                .map(instant)
                .transpose()?
        );
        let deadline = changes
            .get("claim_deadline")
            .unwrap_or(&source["claim_deadline"]);
        if let Some(t) = publish::when(deadline.as_str())?
            && t > proposal["sessions"][0]["starts_at"]
                .as_str()
                .ok_or(BAD)?
                .parse::<Timestamp>()
                .map_err(|_| BAD)?
        {
            return Err(BAD);
        }
        proposal["claim_deadline"] = deadline.clone();
        Ok(Amendment {
            original: source,
            accepted: proposal,
            scope,
            hash,
            version: version.checked_add(1).ok_or(STALE)?,
        })
    }
}
impl Amendment {
    async fn record(
        &self,
        db: &mut PgConnection,
        c: &PgRow,
        reason: &str,
    ) -> Result<(String, String)> {
        let claim = text(c, "id")?;
        let teacher = text(c, "lecturer_id")?;
        let source = self.original.to_string();
        let proposal = self.accepted.to_string();
        let key: String = sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_CORRECT_CHANGES,
        )
        .bind(claim)
        .bind(teacher)
        .bind(reason)
        .bind(&source)
        .bind(&proposal)
        .bind(&self.hash)
        .bind(utc(Timestamp::now()))
        .fetch_one(&mut *db)
        .await?;
        sqlx::query("select set_config('luminovia.financial_amendment','rust-v1',true)")
            .execute(&mut *db)
            .await?;
        let amendment: String = sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_CORRECT_AMENDMENTS,
        )
        .bind(claim)
        .bind(&key)
        .bind(self.version)
        .bind(source)
        .bind(proposal)
        .bind(teacher)
        .fetch_one(&mut *db)
        .await?;
        sqlx::query("select set_config('luminovia.financial_amendment','',true)")
            .execute(&mut *db)
            .await?;
        if self.scope.is_some() && flag(c, "ledger")? {
            let gross = cents(text(c, "gross_amount")?)?;
            let budget = cents(text(c, "gross_total_amount")?)?;
            let rate = integer(&self.accepted["amount"])?;
            let total = integer(&self.accepted["total_amount"])?;
            if budget <= 0 || rate > gross || total > budget {
                return Err(BAD);
            }
            let share = i64::from(
                crate::platform_split::earned_share(budget, budget - total).map_err(|_| INVALID)?,
            );
            sqlx::query("insert into private.correct_ledger(amendment_id,claim_id,organisation_id,currency,gross_amount,gross_total_amount,lecturer_net_amount,lecturer_net_total_amount,platform_amount,platform_total_amount,platform_percent)
 values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5::text::numeric,$6::text::numeric,$7::text::numeric,$8::text::numeric,$9::text::numeric,$10::text::numeric,$11::text::numeric)")
 .bind(&amendment).bind(claim).bind(text(c,"organisation_id")?).bind(text(c,"ledger_currency")?)
 .bind(numeric(gross)).bind(numeric(budget)).bind(numeric(rate)).bind(numeric(total)).bind(numeric(gross-rate)).bind(numeric(budget-total)).bind(numeric(share)).execute(db).await?;
        }
        Ok((key, amendment))
    }
    async fn update(&self, db: &mut PgConnection, j: &PgRow, c: &PgRow, key: &str) -> Result<()> {
        let target = &self.accepted;
        let s = |field: &str| target[field].as_str().ok_or(BAD);
        let keep = flag(c, "ledger")?;
        let life = j
            .try_get::<i32, _>("lifecycle_version")?
            .checked_add(1)
            .ok_or(STALE)?;
        let terms = j
            .try_get::<i32, _>("terms_version")?
            .checked_add(1)
            .ok_or(STALE)?;
        sqlx::query("select set_config('luminovia.offer_revision','rust-v1',true)")
            .execute(&mut *db)
            .await?;
        let n = sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_CORRECT_JOBS,
        )
        .bind(s("title")?)
        .bind(s("scope")?)
        .bind(s("location")?)
        .bind(s("terms")?)
        .bind(target["claim_deadline"].as_str())
        .bind(if keep {
            text(j, "rate_unit")?
        } else {
            s("rate_unit")?
        })
        .bind(if keep {
            text(j, "amount")?.to_owned()
        } else {
            numeric(integer(&target["amount"])?)
        })
        .bind(if keep {
            text(j, "total_amount")?.to_owned()
        } else {
            numeric(integer(&target["total_amount"])?)
        })
        .bind(terms)
        .bind(life)
        .bind(
            crate::invoice_repository::single_capacity::Source::Correct
                .capacity(db, text(j, "id")?)
                .await?,
        )
        .execute(&mut *db)
        .await?;
        if n.rows_affected() != 1 {
            return Err(STALE);
        }
        sqlx::query("select set_config('luminovia.offer_revision','',true)")
            .execute(&mut *db)
            .await?;
        if let Some(run) = target["course_run_id"].as_str() {
            sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_CORRECT_RUNS,
            )
            .bind(s("location")?)
            .execute(&mut *db)
            .await?;
            if target["delivery_type"] == "online"
                && target["location"] != self.original["location"]
            {
                let version = i32::try_from(
                    self.original["readiness"]["version"]
                        .as_i64()
                        .ok_or(INVALID)?,
                )
                .map_err(|_| INVALID)?;
                if version == 0
                    && sqlx::query("select course_run_id from private.correct_readiness")
                        .fetch_optional(&mut *db)
                        .await?
                        .is_none()
                {
                    sqlx::query(crate::activity_facts_sql::CORRECT_INSERT)
                        .bind(run)
                        .bind(s("location")?)
                        .execute(&mut *db)
                        .await?;
                } else {
                    let n = sqlx::query(crate::activity_facts_sql::CORRECT_UPDATE)
                        .bind(s("location")?)
                        .bind(version.checked_add(1).ok_or(STALE)?)
                        .bind(utc(Timestamp::now()))
                        .bind(version)
                        .execute(&mut *db)
                        .await?;
                    if n.rows_affected() != 1 {
                        return Err(STALE);
                    }
                }
                sqlx::query("insert into private.correct_ready_events(course_run_id,actor_id,action,details) values($1::text::uuid,auth.uid(),'assignment_amendment',$2::text::jsonb)").bind(run).bind(json!({"change_id":key}).to_string()).execute(&mut *db).await?;
            }
        }
        Ok(())
    }
}
async fn finish(db: &mut PgConnection, key: &str, reason: &str, change: &Amendment) -> Result<()> {
    let n =
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_CORRECT_CHANGES)
            .bind(key)
            .bind(utc(Timestamp::now()))
            .execute(&mut *db)
            .await?;
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    sqlx::query("insert into private.correct_events(change_id,actor_id,action,note,previous_version) values($1::text::uuid,auth.uid(),'apply_staff_direct',$2,1)")
 .bind(key).bind(reason).execute(&mut *db).await?;
    let payload = json!({"action":"apply_direct_correction","id":key,"version":1,"note":reason});
    sqlx::query("insert into private.correct_operations(actor_id,request_id,payload,result) values(auth.uid(),$3::text::uuid,$1::text::jsonb,$2::text::uuid)").bind(payload.to_string()).bind(key).bind(crate::invoice_repository::request_keys::fresh()?).execute(&mut *db).await?;
    audit(
        db,
        key,
        "assignment.change.apply_direct_correction",
        json!({}),
    )
    .await?;
    use crate::invoice_repository::notification_create::{Assignment, Notice};
    Notice::Correction(Assignment::approved(&change.original, &change.accepted))
        .insert(db, key)
        .await?;
    Ok(())
}
