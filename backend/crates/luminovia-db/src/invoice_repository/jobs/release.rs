//! Whole-assignment cancellation and the seven-day withdrawal workflow.
use super::{
    super::period::{bounded, stamp},
    *,
};
use crate::invoice_repository::jobs::change_activity_dao as changes_dao;
use jiff::Timestamp;
use sqlx::postgres::PgRow;
pub(crate) mod appeals;
mod cancel;
mod dao;
pub(crate) mod decisions;
pub(crate) mod emergency;
pub(crate) mod handover;
pub(super) mod offers;
mod review;
pub(super) mod starts {
    //! Keep the complete assignment history for withdrawals. A released day
    //! still belongs to the original block for the seven-day notice period.
    use super::{PgConnection, PgRow, Result, Timestamp, text};
    use crate::invoice_repository::{amendments, period::earliest};
    use std::collections::HashMap;

    type Starts = HashMap<String, Timestamp>;

    pub(in crate::invoice_repository::jobs) async fn load(
        db: &mut PgConnection,
        rows: &[PgRow],
        key: &str,
    ) -> Result<Starts> {
        let ids = rows
            .iter()
            .map(|row| text(row, key))
            .collect::<Result<Vec<_>>>()?;
        earliest(db, amendments::RELEASE_STARTS, ids).await
    }

    pub(in crate::invoice_repository::jobs) async fn jobs(
        db: &mut PgConnection,
        rows: &[PgRow],
    ) -> Result<Starts> {
        let ids = rows
            .iter()
            .map(|row| text(row, "job_id"))
            .collect::<Result<Vec<_>>>()?;
        earliest(db, amendments::SWAP_STARTS, ids).await
    }

    pub(super) async fn one(db: &mut PgConnection, claim: &str) -> Result<Option<Timestamp>> {
        Ok(earliest(db, amendments::RELEASE_STARTS, vec![claim])
            .await?
            .remove(claim))
    }
}
mod ownership_dao;
mod wire_read_dao;

pub(super) use cancel::cancel;
pub(super) use review::{review, withdraw};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AssignmentWithdrawalsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_job_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CancelJobAssignmentInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    p_claim_id: String,
    p_reason: Option<String>,
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ReviewAssignmentWithdrawalInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Review {
    p_withdrawal_id: String,
    p_approve: bool,
    p_reason: String,
    p_request_id: String,
}

fn short(first: Timestamp, now: Timestamp) -> bool {
    first.as_microsecond().saturating_sub(now.as_microsecond()) < 168 * 3_600_000_000
}
fn reason(raw: &str, min: usize) -> Result<&str> {
    let r = raw.trim_matches(' ');
    if !(min..=1000).contains(&r.chars().count()) || r.contains('\0') {
        return Err(BAD);
    }
    Ok(r)
}
fn text<'a>(r: &'a PgRow, key: &str) -> Result<&'a str> {
    Ok(r.try_get(key)?)
}
fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get(key)?)
}
pub(super) async fn list(db: &mut PgConnection, p: Page) -> Result<Value> {
    let key = p.p_job_id.as_deref().map(id).transpose()?;
    let (manager, teacher): (bool, bool) =
        crate::invoice_repository::projection_dao::market_actor()
            .record_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let now = Timestamp::now();
    // Read one bounded snapshot. SQL limits each mutually exclusive status
    // range, while Rust applies the cross-range pending-first ordering.
    let items = dao::items(db, key.as_deref()).await?;
    let ordered = crate::invoice_repository::period::priority_page(items, 200, |r| {
        Ok((
            text(r, "status")? == "pending",
            stamp(text(r, "created_at")?)?,
        ))
    })?;
    let item_starts = if manager {
        starts::load(db, &ordered, "claim_id").await?
    } else {
        Default::default()
    };
    let mut requests = Vec::with_capacity(ordered.len());
    for r in ordered {
        let state = text(&r, "status")?;
        let can = reviewable(
            &r,
            manager,
            now,
            item_starts.get(text(&r, "claim_id")?).copied(),
        )?;
        requests.push(json!({"id":text(&r,"id")?,"claim_id":text(&r,"claim_id")?,"job_id":text(&r,"job_id")?,"job_title":text(&r,"title")?,
 "lecturer_id":text(&r,"lecturer_id")?,"lecturer_name":text(&r,"display_name")?,"status":state,"reason":text(&r,"reason")?,
 "review_reason":r.try_get::<Option<&str>,_>("review_reason")?,"created_at":instant(text(&r,"created_at")?)?,
 "resolved_at":r.try_get::<Option<&str>,_>("resolved_at")?.map(instant).transpose()?,"can_review":can}))
    }
    let rows = bounded(dao::claims(db, key.as_deref()).await?)?;
    let starts_by_claim = starts::load(db, &rows, "id").await?;
    let mut claims = Vec::with_capacity(rows.len());
    let mut ranked = Vec::with_capacity(rows.len());
    for r in &rows {
        let id = text(r, "id")?;
        if let Some(&start) = starts_by_claim.get(id) {
            ranked.push((start, id, r));
        }
    }
    ranked.sort_unstable_by_key(|&(start, id, _)| (start, id));
    for (start, claim_id, r) in ranked {
        let can = teacher
            && start > now
            && !flag(r, "emergency")?
            && !flag(r, "invoiced")?
            && !flag(r, "pending")?;
        claims.push(json!({"claim_id":claim_id,"starts_at":start.to_string(),"can_withdraw":can,"requires_approval":short(start,now)}))
    }
    Ok(json!({"items":requests,"claims":claims,"can_review":manager}))
}

struct Locked {
    claim: String,
    job: String,
    teacher: String,
    own: bool,
    first: Timestamp,
    state: String,
    capacity: i32,
    version: i32,
}
impl Locked {
    async fn load(db: &mut PgConnection, claim: String) -> Result<Self> {
        Self::acquire(db, claim, false, false).await
    }
    async fn load_allow_started(db: &mut PgConnection, claim: String) -> Result<Self> {
        Self::acquire(db, claim, false, true).await
    }
    async fn acquire(
        db: &mut PgConnection,
        claim: String,
        day: bool,
        allow_started: bool,
    ) -> Result<Self> {
        local_context!(&mut *db, "release_id" => &claim).await?;
        let (job, teacher): (String, String) =
            crate::invoice_repository::projection_dao::release_target()
                .record_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        crate::invoice_repository::context_dao::Lock::key(&teacher)
            .acquire(&mut *db)
            .await?;
        let (state, capacity, version) =
            crate::invoice_repository::projection_dao::release_write_jobs_by_status()
                .record_one::<(String, i32, i32)>(&mut *db)
                .await?;
        let current: String = crate::invoice_repository::projection_dao::release_write_claims()
            .scalar_one(&mut *db)
            .await?;
        if current != "confirmed" && !day {
            return Err(STALE);
        }
        let row = crate::invoice_repository::projection_dao::release_claims_v2_for_id(&claim)
            .row_one(&mut *db)
            .await?;
        let first = starts::one(db, &claim).await?.ok_or(BAD)?;
        if !day
            && (flag(&row, "invoiced")?
                || flag(&row, "emergency")?
                || (!allow_started && first <= Timestamp::now()))
        {
            return Err(BAD);
        }
        Ok(Self {
            claim,
            job,
            teacher,
            own: flag(&row, "own")?,
            first,
            state,
            capacity,
            version,
        })
    }
}
async fn request_lock(db: &mut PgConnection, request: &str) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::actor("job-request:", request)
        .acquire(db)
        .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, action: &str, resource: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::RELEASE_WRITE_AUDIT
        .record(db, action, resource, &details)
        .await?;
    Ok(())
}
async fn notify(
    db: &mut PgConnection,
    kind: &str,
    resource: &str,
    people: &[String],
) -> Result<()> {
    crate::invoice_repository::notification_create::Notice::Release { kind, people }
        .insert(db, resource)
        .await?;
    Ok(())
}

pub(super) async fn transfer(db: &mut PgConnection, key: &str, directed: bool) -> Result<()> {
    let old = Locked::load(db, key.to_owned()).await?;
    close_assignment(db, &old.claim).await?;
    // A replacement transfers ownership even when the previous instructor
    // remains a room member through an independent enrolment.
    crate::invoice_repository::row_dao::release_write_runs()
        .optional(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::release_write_rooms()
        .drain(&mut *db)
        .await?;
    wire_read_dao::transfer_rooms(db, &old.teacher).await?;
    old.leave(db).await?;
    crate::invoice_repository::insert_dao::release_write_events(
        &mut *db,
        key,
        if directed {
            "substituted_out"
        } else {
            "cancelled"
        },
    )
    .await?;
    if directed {
        notify(db, "claim_cancelled", key, &[old.teacher]).await?
    }
    Ok(())
}

async fn retire_pending(db: &mut PgConnection, cancelled: bool) -> Result<()> {
    let resolved_at = crate::invoice_repository::period::write_time();
    changes_dao::supersede(&resolved_at).apply(db).await?;
    if !cancelled {
        // A partial sick day keeps the assignment. The emergency hook
        // retires pending handovers silently in this case.
        changes_dao::silent(&resolved_at).apply(db).await?;
        return Ok(());
    }
    let pending = changes_dao::recipients(db, &resolved_at).await?;
    for (offer, recipient) in bounded(pending)? {
        crate::invoice_repository::notification_create::Notice::Closed { user: &recipient }
            .insert(db, &offer)
            .await?;
    }
    Ok(())
}
async fn close_assignment(db: &mut PgConnection, claim: &str) -> Result<()> {
    retire_pending(db, true).await?;
    let now = Timestamp::now().to_string();
    let retired = dao::retired(db).await?;
    local_context!(&mut *db,
        "handoff" => "rust-v1",
        "retired_claim" => retired.unwrap_or_default(),
    )
    .await?;
    let milestone = crate::invoice_repository::course_hooks::Milestone::Released
        .arm(db, true)
        .await?;
    if crate::invoice_repository::jobs::author_dao::release()
        .apply(db)
        .await?
        != 1
    {
        return Err(STALE);
    }
    milestone.finish(db, claim).await?;
    local_context!(&mut *db,
        "retired_claim" => "",
        "handoff" => "",
    )
    .await?;
    wire_read_dao::release_slots(db, &now).await?;
    Ok(())
}

pub(super) async fn cancel_amendment(
    db: &mut PgConnection,
    claim: &str,
    reason: &str,
    request: &str,
) -> Result<()> {
    cancel(
        db,
        Request {
            p_claim_id: claim.into(),
            p_reason: Some(reason.into()),
            p_request_id: request.into(),
        },
    )
    .await?;
    Ok(())
}

fn reviewable(r: &PgRow, manager: bool, now: Timestamp, first: Option<Timestamp>) -> Result<bool> {
    Ok(manager
        && !flag(r, "own")?
        && text(r, "status")? == "pending"
        && text(r, "claim_status")? == "confirmed"
        && !flag(r, "invoiced")?
        && !flag(r, "emergency")?
        && first.is_some_and(|t| t > now))
}
