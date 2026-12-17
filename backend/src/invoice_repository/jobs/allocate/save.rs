//! Write the accepted fee and its matching ledger entry together. Use cents
//! and basis points throughout, including for a zero personal fee.
#[path = "room_dao.rs"]
mod room_dao;
mod wire_read_dao;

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
        let claim = crate::invoice_repository::jobs::author_dao::Claim {
            job: &self.key,
            teacher: &self.person,
            request: &self.request,
            amount: decimal(net.rate)?,
            total: decimal(net.total)?,
            currency: text(job, "currency")?,
            unit: text(job, "rate_unit")?,
            terms: text(job, "terms")?,
            version: job.try_get("terms_version")?,
            contract,
        }
        .create()
        .save(db)
        .await?;
        crate::invoice_repository::assignment_snapshot::capture(db, &claim).await?;
        crate::invoice_repository::claim_rules::clear(db).await?;
        milestone.finish(db, &claim).await?;
        if self.override_missing {
            crate::invoice_repository::insert_dao::allocate_overrides(db, &claim).await?;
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
        crate::invoice_repository::jobs::access_dao::Ledger {
            claim,
            job: &self.key,
            customer: job.try_get("customer")?,
            lecturer: &self.person,
            gross: decimal(rate)?,
            total: decimal(total)?,
            percent: decimal(bp)?,
            platform: decimal(platform)?,
            net: decimal(net.rate)?,
            net_total: decimal(net.total)?,
            currency,
            snapshot,
        }
        .save(db)
        .await?;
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
        let saved = crate::invoice_repository::jobs::job_revision_dao::advance(
            crate::invoice_repository::jobs::job_revision_dao::Scope::Allocate(state),
            &self.key,
            next,
            version,
            crate::invoice_repository::single_capacity::Source::Allocate
                .capacity(db, &self.key)
                .await?,
        )
        .save(db)
        .await?;
        if saved != Some(next) {
            return Err(STALE);
        }
        crate::invoice_repository::orders::confirmed(db, claim).await?;
        wire_read_dao::confirmed_event(db, claim).await?;
        crate::invoice_repository::notification_create::Notice::Claim(&self.person)
            .insert(db, claim)
            .await?;
        let room = crate::invoice_repository::projection_dao::allocate_rooms_for_job_id(&self.key)
            .scalar_optional::<String>(&mut *db)
            .await?;
        let room = match room {
            Some(room) => room,
            None => crate::invoice_repository::course_ownership::create_room(db, &self.key).await?,
        };
        self.join(db, &room, false).await?;
        wire_read_dao::room_owner(db, &self.person, &room).await?;
        if self.review.is_some() {
            let details = json!({"job_id":self.key,"lecturer_id":self.person});
            crate::invoice_repository::journal_dao::allocate_audit(
                &mut *db,
                claim,
                &(details.to_string()),
            )
            .await?;
        }
        if let Some(run) = crate::invoice_repository::projection_dao::allocate_runs()
            .scalar_optional::<String>(&mut *db)
            .await?
            && let Some(room) = room_dao::participant_course(&mut *db, &run).await?
        {
            self.join(db, &room, true).await?;
        }
        Ok(())
    }
    async fn join(&self, db: &mut PgConnection, room: &str, course: bool) -> Result<()> {
        let prior: Option<bool> =
            crate::invoice_repository::projection_dao::allocate_members_for_room_id(room)
                .scalar_optional(&mut *db)
                .await?;
        if course {
            let active = prior == Some(true);
            if !crate::invoice_repository::jobs::access_dao::assign(db, room, active).await? {
                wire_read_dao::origin(db, room, &self.person, active).await?;
            }
            if active {
                return Ok(());
            }
        }
        if prior.is_some() {
            let joined_at = jiff::Timestamp::now().to_string();
            wire_read_dao::rejoin(db, room, &joined_at).await?;
        } else {
            crate::invoice_repository::insert_dao::allocate_members(db, room, &self.person)
                .await?;
        }
        Ok(())
    }
}
