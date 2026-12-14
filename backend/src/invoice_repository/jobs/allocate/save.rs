//! Write the accepted fee and its matching ledger entry together. Use cents
//! and basis points throughout, including for a zero personal fee.
use super::*;
use crate::{invoice_repository::records::cents, platform_split::Budget};

fn decimal(n: i64) -> Result<String> {
    if n < 0 {
        return Err(INVALID);
    }
    Ok(format!("{}.{:02}", n / 100, n % 100))
}
fn parsed(job: &PgRow, key: &str) -> Result<Option<Value>> {
    job.try_get::<Option<&str>, _>(key)?
        .map(|s| serde_json::from_str(s).map_err(|_| INVALID))
        .transpose()
}
impl Command {
    pub(super) async fn insert(
        &self,
        db: &mut PgConnection,
        job: &PgRow,
        net: Budget,
        contract: Option<&str>,
    ) -> Result<String> {
        crate::invoice_repository::claim_rules::check(
            db,
            &self.key,
            &self.person,
            &self.request,
            true,
        )
        .await?;
        crate::invoice_repository::orders::begin(db).await?;
        let milestone = crate::invoice_repository::course_hooks::Milestone::Assigned
            .arm(db, true)
            .await?;
        let claim: String = sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_ALLOCATE_CLAIMS,
        )
        .bind(&self.key)
        .bind(&self.person)
        .bind(&self.request)
        .bind(decimal(net.rate)?)
        .bind(decimal(net.total)?)
        .bind(text(job, "currency")?)
        .bind(text(job, "rate_unit")?)
        .bind(text(job, "terms")?)
        .bind(job.try_get::<i32, _>("terms_version")?)
        .bind(contract)
        .fetch_one(&mut *db)
        .await?;
        crate::invoice_repository::assignment_snapshot::capture(db, &claim).await?;
        crate::invoice_repository::claim_rules::clear(db).await?;
        milestone.finish(db, &claim).await?;
        if self.override_missing {
            sqlx::query("insert into private.allocate_overrides(claim_id) values($1::text::uuid)")
                .bind(&claim)
                .execute(db)
                .await?;
        }
        Ok(claim)
    }
    pub(super) async fn record(
        &self,
        db: &mut PgConnection,
        claim: &str,
        job: &PgRow,
        net: Budget,
        detail: Option<Value>,
    ) -> Result<()> {
        let Some(currency) = job.try_get::<Option<&str>, _>("gross_currency")? else {
            return Ok(());
        };
        if currency != text(job, "currency")? {
            return Err(STALE);
        }
        let mut rate = cents(text(job, "gross_amount")?)?;
        let mut total = cents(text(job, "gross_total_amount")?)?;
        let snapshot = if let Some(mut detail) = detail {
            total = cents(&detail["customer_total"].to_string())?;
            if net.total != cents(&detail["lecturer_total"].to_string())? {
                return Err(STALE);
            }
            if text(job, "rate_unit")? == "fixed_total" {
                rate = total
            }
            let Some(Value::Object(plan)) = parsed(job, "training_components")? else {
                return Err(INVALID);
            };
            detail.as_object_mut().ok_or(INVALID)?.extend(plan);
            detail["creation_preset"] =
                parsed(job, "training_creation_preset")?.unwrap_or(Value::Null);
            Some(detail.to_string())
        } else {
            None
        };
        let platform = total
            .checked_sub(net.total)
            .filter(|n| *n >= 0)
            .ok_or(STALE)?;
        let bp =
            i64::from(crate::platform_split::earned_share(total, platform).map_err(|_| STALE)?);
        sqlx::query("insert into private.allocate_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,
 lecturer_net_amount,lecturer_net_total_amount,currency,training_snapshot)
 values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4::text::uuid,$5::text::numeric,$6::text::numeric,$7::text::numeric,$8::text::numeric,
 $9::text::numeric,$10::text::numeric,$11,$12::text::jsonb)")
 .bind(claim).bind(&self.key).bind(job.try_get::<Option<&str>,_>("customer")?).bind(&self.person).bind(decimal(rate)?).bind(decimal(total)?)
 .bind(decimal(bp)?).bind(decimal(platform)?).bind(decimal(net.rate)?).bind(decimal(net.total)?).bind(currency).bind(snapshot).execute(db).await?;
        Ok(())
    }
    pub(super) async fn confirm(
        &self,
        db: &mut PgConnection,
        claim: &str,
        state: &str,
        version: i32,
    ) -> Result<()> {
        let next = version.checked_add(1).ok_or(STALE)?;
        let saved: Option<i32> = sqlx::query_scalar(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_ALLOCATE_JOBS,
        )
        .bind(state)
        .bind(next)
        .bind(&self.key)
        .bind(version)
        .bind(
            crate::invoice_repository::single_capacity::Source::Allocate
                .capacity(db, &self.key)
                .await?,
        )
        .fetch_optional(&mut *db)
        .await?;
        if saved != Some(next) {
            return Err(STALE);
        }
        crate::invoice_repository::orders::confirmed(db, claim).await?;
        sqlx::query("insert into private.allocate_events(claim_id,actor_id,event_type) values ($1::text::uuid,auth.uid(),'confirmed')").bind(claim).execute(&mut *db).await?;
        crate::invoice_repository::notification_create::Notice::Claim(&self.person)
            .insert(db, claim)
            .await?;
        let room = sqlx::query_scalar::<_, String>(
            "select id::text from private.allocate_rooms where job_id=$1::text::uuid for update",
        )
        .bind(&self.key)
        .fetch_optional(&mut *db)
        .await?;
        let room = match room {
            Some(room) => room,
            None => crate::invoice_repository::course_ownership::create_room(db, &self.key).await?,
        };
        self.join(db, &room, false).await?;
        sqlx::query("update private.allocate_rooms set owner_id=$1::text::uuid where id=$2::text::uuid and owner_id is null")
 .bind(&self.person).bind(room).execute(&mut *db).await?;
        if self.review.is_some() {
            let details = json!({"job_id":self.key,"lecturer_id":self.person});
            sqlx::query(crate::admin_activity::ALLOCATE_AUDIT)
                .bind(claim)
                .bind(details.to_string())
                .execute(&mut *db)
                .await?;
        }
        if let Some(run)=sqlx::query_scalar::<_,String>("select id::text from private.allocate_runs for no key update").fetch_optional(&mut *db).await?
 &&let Some(room)=sqlx::query_scalar::<_,String>("select id::text from private.allocate_rooms where course_run_id=$1::text::uuid and kind='participant_course' for update")
 .bind(run).fetch_optional(&mut *db).await?{
 self.join(db,&room,true).await?;
 }
        Ok(())
    }
    async fn join(&self, db: &mut PgConnection, room: &str, course: bool) -> Result<()> {
        let prior:Option<bool>=sqlx::query_scalar("select removed_at is null from private.allocate_members where room_id=$1::text::uuid for update").bind(room).fetch_optional(&mut *db).await?;
        if course {
            let active = prior == Some(true);
            let n=sqlx::query("update private.allocate_origins set assignment=true,manual=manual and $2,unknown=unknown and $2 where room_id=$1::text::uuid")
 .bind(room).bind(active).execute(&mut *db).await?;
            if n.rows_affected() == 0 {
                sqlx::query("insert into private.allocate_origins(room_id,user_id,assignment,unknown) values($1::text::uuid,$2::text::uuid,true,$3)")
 .bind(room).bind(&self.person).bind(active).execute(&mut *db).await?;
            }
            if active {
                return Ok(());
            }
        }
        if prior.is_some() {
            let joined_at = jiff::Timestamp::now().to_string();
            sqlx::query("update private.allocate_members set removed_at=null,joined_at=$2::text::timestamptz where room_id=$1::text::uuid").bind(room).bind(joined_at).execute(db).await?;
        } else {
            sqlx::query("insert into private.allocate_members(room_id,user_id) values($1::text::uuid,$2::text::uuid)").bind(room).bind(&self.person).execute(db).await?;
        }
        Ok(())
    }
}
