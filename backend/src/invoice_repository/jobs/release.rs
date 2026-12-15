//! Whole-assignment cancellation and the seven-day withdrawal workflow.
use super::{
    super::period::{bounded, stamp},
    *,
};
use jiff::Timestamp;
use sqlx::postgres::PgRow;
pub(super) mod appeals;
mod cancel;
pub(super) mod decisions;
pub(super) mod emergency;
pub(super) mod handover;
pub(super) mod offers;
mod review;
pub(super) mod starts;

pub(super) use cancel::cancel;
pub(super) use review::{review, withdraw};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_job_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    p_claim_id: String,
    p_reason: Option<String>,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Review {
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
        sqlx::query_as("select manager,teacher from private.market_actor")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let now = Timestamp::now();
    // Read one bounded snapshot. SQL limits each mutually exclusive status
    // range, while Rust applies the cross-range pending-first ordering.
    let items=sqlx::query("select * from (
 (select id::text,claim_id::text,job_id::text,title,lecturer_id::text,display_name,status,reason,review_reason,
  created_at::text,resolved_at::text,claim_status,invoiced,own,emergency
  from private.release_items_v2 w where status='pending' and ($1::text is null or job_id=$1::text::uuid)
  order by w.created_at desc,w.id limit 200)
 union all
 (select id::text,claim_id::text,job_id::text,title,lecturer_id::text,display_name,status,reason,review_reason,
  created_at::text,resolved_at::text,claim_status,invoiced,own,emergency
  from private.release_items_v2 w where status<>'pending' and ($1::text is null or job_id=$1::text::uuid)
  order by w.created_at desc,w.id limit 200)
 ) ranges")
 .bind(&key).fetch_all(&mut *db).await?;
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
    let rows=bounded(sqlx::query("select c.id::text,emergency,invoiced,
 exists(select from private.release_items_v2 w where w.claim_id=c.id and w.status='pending') pending
 from private.release_claims_v2 c where c.own and c.status='confirmed' and ($1::text is null or c.job_id=$1::text::uuid) limit 50001").bind(key).fetch_all(&mut *db).await?)?;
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
        Self::acquire(db, claim, false).await
    }
    async fn acquire(db: &mut PgConnection, claim: String, day: bool) -> Result<Self> {
        sqlx::query("select set_config('luminovia.release_id',$1,true)")
            .bind(&claim)
            .execute(&mut *db)
            .await?;
        let (job, teacher): (String, String) =
            sqlx::query_as("select job_id::text,lecturer_id::text from private.release_target")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(&teacher)
            .execute(&mut *db)
            .await?;
        let (state,capacity,version)=sqlx::query_as::<_,(String,i32,i32)>("select status,capacity::int,lifecycle_version from private.release_write_jobs for update").fetch_one(&mut *db).await?;
        let current: String =
            sqlx::query_scalar("select status from private.release_write_claims for update")
                .fetch_one(&mut *db)
                .await?;
        if current != "confirmed" && !day {
            return Err(STALE);
        }
        let row = sqlx::query(
            "select own,invoiced,emergency from private.release_claims_v2 where id=$1::text::uuid",
        )
        .bind(&claim)
        .fetch_one(&mut *db)
        .await?;
        let first = starts::one(db, &claim).await?.ok_or(BAD)?;
        if !day
            && (flag(&row, "invoiced")? || flag(&row, "emergency")? || first <= Timestamp::now())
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
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('job-request:'||auth.uid()::text||$1,0))",
    )
    .bind(request)
    .execute(db)
    .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, action: &str, resource: &str, details: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::RELEASE_WRITE_AUDIT)
        .bind(action)
        .bind(resource)
        .bind(details.to_string())
        .execute(db)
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
    sqlx::query("select id from private.release_write_runs for update")
        .fetch_optional(&mut *db)
        .await?;
    sqlx::query("select id from private.release_write_rooms order by id for update")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query(
        "update private.release_write_rooms set owner_id=auth.uid() where owner_id=$1::text::uuid",
    )
    .bind(&old.teacher)
    .execute(&mut *db)
    .await?;
    old.leave(db).await?;
    sqlx::query("insert into private.release_write_events(claim_id,actor_id,event_type) values ($1::text::uuid,auth.uid(),$2)").bind(key).bind(if directed{"substituted_out"}else{"cancelled"}).execute(&mut *db).await?;
    if directed {
        notify(db, "claim_cancelled", key, &[old.teacher]).await?
    }
    Ok(())
}

async fn retire_pending(db: &mut PgConnection, cancelled: bool) -> Result<()> {
    let resolved_at = crate::invoice_repository::period::write_time();
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_RELEASE_WRITE_ITEMS_2,
    )
    .bind(&resolved_at)
    .execute(&mut *db)
    .await?;
    if !cancelled {
        // A partial sick day keeps the assignment. The emergency hook
        // retires pending handovers silently in this case.
        sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_HANDOFF_CLOSE_PENDING,
        )
        .bind(&resolved_at)
        .execute(db)
        .await?;
        return Ok(());
    }
    let pending = sqlx::query_as::<_, (String, String)>(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_HANDOFF_CLOSE_PENDING_2,
    )
    .bind(&resolved_at)
    .fetch_all(&mut *db)
    .await?;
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
    let retired:Option<String>=sqlx::query_scalar("select id::text from private.release_target where (select allowed from private.release_retired)").fetch_optional(&mut *db).await?;
    sqlx::query("select set_config('luminovia.handoff','rust-v1',true),set_config('luminovia.retired_claim',$1,true)")
        .bind(retired.unwrap_or_default())
        .execute(&mut *db)
        .await?;
    let milestone = crate::invoice_repository::course_hooks::Milestone::Released
        .arm(db, true)
        .await?;
    if sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_RELEASE_WRITE_CLAIMS,
    )
    .execute(&mut *db)
    .await?
    .rows_affected()
        != 1
    {
        return Err(STALE);
    }
    milestone.finish(db, claim).await?;
    sqlx::query("select set_config('luminovia.retired_claim','',true),set_config('luminovia.handoff','',true)")
        .execute(&mut *db)
        .await?;
    sqlx::query("update private.release_write_slots set released_at=$1::text::timestamptz where released_at is null").bind(&now).execute(db).await?;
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
