//! A company decision is independent of payment authority. If a bill
//! exists only finance can finish the rejection, after resolving every line.
use super::*;
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Choice {
    p_claim_id: String,
    p_decision: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Target {
    p_claim: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Resolve {
    p_claim: String,
    p_note: String,
}
pub(in crate::invoice_repository::jobs) async fn reviews(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    sqlx::query("select id from private.analytics_actor where finance")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let mut bills = BTreeMap::<String, Vec<Value>>::new();
    for row in bounded(sqlx::query("select claim_id::text,number,status::text from private.decision_invoices order by created_at,id limit 50001").fetch_all(&mut *db).await?)?{
  bills.entry(row.try_get(0)?).or_default().push(json!({"number":row.try_get::<&str,_>(1)?,"status":row.try_get::<&str,_>(2)?}));
 }
    let mut items = vec![];
    for row in bounded(sqlx::query("select id::text,job_id::text,title,display_name,decided_at::text from private.decision_pending d order by d.decided_at,d.id limit 50001").fetch_all(db).await?)?{
  let key:&str=row.try_get(0)?;
  items.push(json!({"claim_id":key,"job_id":row.try_get::<&str,_>(1)?,"job_title":row.try_get::<&str,_>(2)?,"lecturer_name":row.try_get::<&str,_>(3)?,
   "requested_at":instant(row.try_get(4)?)?,"invoices":bills.remove(key).unwrap_or_default()}));
 }
    Ok(Value::Array(items))
}
struct Decision {
    claim: String,
    job: String,
    teacher: String,
    own: bool,
    billed: bool,
    emergency: bool,
    status: String,
    state: String,
    capacity: i32,
    version: i32,
    deadline: Option<Timestamp>,
    previous: Option<String>,
}
impl Decision {
    async fn lock(db: &mut PgConnection, key: &str) -> Result<Self> {
        let claim = id(key)?;
        sqlx::query("select set_config('luminovia.release_id',$1,true)")
            .bind(&claim)
            .execute(&mut *db)
            .await?;
        sqlx::query("select id from private.decision_write_profiles for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        let t=sqlx::query("select job_id::text,lecturer_id::text,own,billed,emergency from private.decision_target").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let teacher: String = t.try_get(1)?;
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(&teacher)
            .execute(&mut *db)
            .await?;
        let job=sqlx::query("select status,capacity::int,lifecycle_version,claim_deadline::text from private.release_write_jobs for update").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let status =
            sqlx::query_scalar("select status from private.release_write_claims for update")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        let previous =
            sqlx::query_scalar("select decision from private.decision_write_items for update")
                .fetch_optional(db)
                .await?;
        Ok(Self {
            claim,
            job: t.try_get(0)?,
            teacher,
            own: t.try_get(2)?,
            billed: t.try_get(3)?,
            emergency: t.try_get(4)?,
            status,
            state: job.try_get(0)?,
            capacity: job.try_get(1)?,
            version: job.try_get(2)?,
            deadline: job.try_get::<Option<&str>, _>(3)?.map(stamp).transpose()?,
            previous,
        })
    }
    async fn save(&self, db: &mut PgConnection, decision: &str) -> Result<()> {
        if self.previous.is_some() {
            sqlx::query("update private.decision_write_items set decision=$1,decided_by=auth.uid(),decided_at=$2::text::timestamptz").bind(decision).bind(jiff::Timestamp::now().to_string()).execute(db).await?;
        } else {
            sqlx::query("insert into private.decision_write_items(claim_id,decision,decided_by) values($1::text::uuid,$2,auth.uid())").bind(&self.claim).bind(decision).execute(db).await?;
        }
        Ok(())
    }
    async fn audit(&self, db: &mut PgConnection, action: &str, mut details: Value) -> Result<()> {
        details["job_id"] = json!(self.job);
        sqlx::query(crate::admin_activity::DECISION_WRITE_AUDIT)
            .bind(action)
            .bind(&self.claim)
            .bind(details.to_string())
            .execute(db)
            .await?;
        Ok(())
    }
    async fn future(&self, db: &mut PgConnection) -> Result<Timestamp> {
        let at: String = sqlx::query_scalar(
            "select starts_at::text from private.decision_sessions s order by s.starts_at limit 1",
        )
        .fetch_optional(db)
        .await?
        .ok_or(BAD)?;
        let first = stamp(&at)?;
        if first <= Timestamp::now() {
            return Err(BAD);
        }
        Ok(first)
    }
    async fn cancel(&self, db: &mut PgConnection, first: Timestamp, why: &str) -> Result<bool> {
        if self.emergency {
            return Err(BAD);
        }
        let clear = matches!(self.state.as_str(), "filled" | "published")
            && self.deadline.is_some_and(|t| t <= Timestamp::now());
        let version = if clear {
            sqlx::query("select set_config('luminovia.offer_revision','rust-v1',true)")
                .execute(&mut *db)
                .await?;
            let next = self.version.checked_add(1).ok_or(STALE)?;
            let changed = sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_RELEASE_WRITE_JOBS_2,
            )
            .bind(next)
            .bind(self.version)
            .bind(
                crate::invoice_repository::single_capacity::Source::Release
                    .capacity(db, &self.job)
                    .await?,
            )
            .execute(&mut *db)
            .await?;
            if changed.rows_affected() != 1 {
                return Err(STALE);
            }
            next
        } else {
            self.version
        };
        let source = Locked {
            claim: self.claim.clone(),
            teacher: self.teacher.clone(),
            job: self.job.clone(),
            own: self.own,
            first,
            state: self.state.clone(),
            capacity: self.capacity,
            version,
        };
        source.company_release(db, why).await?;
        Ok(clear)
    }
}
pub(in crate::invoice_repository::jobs) async fn decide(
    db: &mut PgConnection,
    p: Choice,
) -> Result<Value> {
    let choice = p.p_decision.as_str();
    if !matches!(choice, "accepted" | "rejected") {
        return Err(BAD);
    }
    let d = Decision::lock(db, &p.p_claim_id).await?;
    if d.previous.as_deref() == Some(choice) {
        return Ok(Value::Null);
    }
    if d.status != "confirmed" {
        return Err(STALE);
    }
    if d.previous.as_deref() == Some("review_required") {
        return if choice == "rejected" {
            Ok(Value::Null)
        } else {
            Err(STALE)
        };
    }
    let mut cleared = false;
    if choice == "rejected" {
        let first = d.future(db).await?;
        if d.billed {
            d.save(db, "review_required").await?;
            d.audit(db, "company.lecturer_rejection_finance_review", json!({}))
                .await?;
            return Ok(Value::Null);
        }
        d.save(db, choice).await?;
        cleared = d.cancel(db, first, "Company rejected lecturer").await?;
    } else {
        d.save(db, choice).await?;
    }
    d.audit(
        db,
        &format!("company.lecturer_{choice}"),
        json!({"expired_claim_deadline_cleared":cleared}),
    )
    .await?;
    Ok(Value::Null)
}
pub(in crate::invoice_repository::jobs) async fn release(
    db: &mut PgConnection,
    p: Target,
) -> Result<Value> {
    let d = Decision::lock(db, &p.p_claim).await?;
    if d.previous.as_deref() != Some("rejected") {
        return Err(BAD);
    }
    let count=sqlx::query("update private.decision_write_rejections set rejection_released_at=$1::text::timestamptz,rejection_released_by=auth.uid() where rejection_released_at is null").bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?.rows_affected();
    if count > 0 {
        d.audit(
            db,
            "company.lecturer_rejection_released",
            json!({"released_decisions":count}),
        )
        .await?;
    }
    Ok(Value::Null)
}
pub(in crate::invoice_repository::jobs) async fn resolve(
    db: &mut PgConnection,
    p: Resolve,
) -> Result<Value> {
    let note = p.p_note.trim();
    if !(10..=1000).contains(&note.chars().count()) || note.contains('\0') {
        return Err(BAD);
    }
    let d = Decision::lock(db, &p.p_claim).await?;
    if d.previous.as_deref() == Some("rejected")
        && d.status == "cancelled"
        && sqlx::query("select claim_id from private.decision_write_reviews")
            .fetch_optional(&mut *db)
            .await?
            .is_some()
    {
        return Ok(Value::Null);
    }
    if d.previous.as_deref() != Some("review_required") || d.status != "confirmed" || !d.billed {
        return Err(STALE);
    }
    let first = d.future(db).await?;
    let bills = bounded(
        sqlx::query(
            "select id from private.decision_write_invoices order by id limit 50001 for update",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    if bills.is_empty() {
        return Err(STALE);
    }
    let rows=bounded(sqlx::query("select status::text,active,paid from private.decision_invoices where claim_id=$1::text::uuid limit 50001").bind(&d.claim).fetch_all(&mut *db).await?)?;
    if rows.len() != bills.len() {
        return Err(STALE);
    }
    for row in rows {
        if !matches!(row.try_get::<&str, _>(0)?, "rejected" | "cancelled")
            || row.try_get::<bool, _>(1)?
            || row.try_get::<bool, _>(2)?
        {
            return Err(STALE);
        }
    }
    sqlx::query("insert into private.decision_write_reviews(claim_id,reviewer_id,note) values($1::text::uuid,auth.uid(),$2)").bind(&d.claim).bind(note).execute(&mut *db).await?;
    sqlx::query("update private.decision_write_items set decision='rejected' where decision='review_required'").execute(&mut *db).await?;
    d.cancel(db, first, "Company rejection after financial review")
        .await?;
    d.audit(
        db,
        "company.rejection_finance_resolved",
        json!({"note":note}),
    )
    .await?;
    Ok(Value::Null)
}
