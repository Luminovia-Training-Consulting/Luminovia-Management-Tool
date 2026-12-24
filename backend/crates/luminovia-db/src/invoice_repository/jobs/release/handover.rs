//! Batch eligibility for staff replacements. Cancellation and the new
//! acceptance run in a savepoint so a failed handover retains the original.
use super::*;
use crate::invoice_repository::single_capacity::SourceExt as _;
use sqlx::Connection;
use std::collections::BTreeSet;

mod wire_read_dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobReplacementCandidatesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_claim_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReplaceJobLecturerInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Command {
    p_claim_id: String,
    p_lecturer_id: String,
    p_terms_version: i32,
    p_expected_job_version: i32,
    p_request_id: String,
    p_reason: String,
}
fn status(s: &str) -> Value {
    json!({"status":s})
}
async fn source(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    let row = crate::invoice_repository::projection_dao::handover_claims_for_id(key)
        .row_optional(db)
        .await?
        .ok_or(BAD)?;
    if flag(&row, "block")? && (!flag(&row, "courses")? || !flag(&row, "staff")?) {
        return Err(DENIED);
    }
    Ok(row)
}
pub(in crate::invoice_repository::jobs) async fn replaceable(
    db: &mut PgConnection,
    key: &str,
    row: &PgRow,
) -> Result<bool> {
    if text(row, "status")? != "confirmed"
        || !matches!(text(row, "job_status")?, "published" | "filled")
        || flag(row, "invoiced")?
        || flag(row, "billed")?
        || flag(row, "occupied")?
        || flag(row, "emergency")?
    {
        return Ok(false);
    }
    let actual = bounded(wire_read_dao::sessions(db, key).await?)?;
    if actual.is_empty() || actual.iter().any(|r| r.2) || stamp(&actual[0].0)? <= Timestamp::now() {
        return Ok(false);
    }
    let expected = bounded(wire_read_dao::slots(db, text(row, "job_id")?).await?)?;
    Ok(actual.into_iter().map(|(a, b, _)| (a, b)).eq(expected))
}

pub(in crate::invoice_repository::jobs) async fn allowed(
    db: &mut PgConnection,
    key: &str,
    now: Timestamp,
) -> Result<Option<BTreeSet<String>>> {
    let Some((provisional, approved, deadline)) = wire_read_dao::block(db, key).await? else {
        return Ok(None);
    };
    let mut ids = BTreeSet::new();
    if !provisional
        && approved
        && deadline
            .as_deref()
            .map(stamp)
            .transpose()?
            .is_none_or(|d| d > now)
    {
        let rows = bounded(
            crate::invoice_repository::projection_dao::handover_training_ends_for_job_id(key)
                .record_all::<(String, String, bool, Option<String>)>(db)
                .await?,
        )?;
        let mut latest =
            std::collections::HashMap::<String, (String, bool, Option<Timestamp>)>::new();
        for (id, state, reserved, end) in rows {
            let end = end.as_deref().map(stamp).transpose()?;
            let entry = latest.entry(id).or_insert((state, reserved, None));
            if let Some(end) = end {
                entry.2 = Some(entry.2.map_or(end, |current| current.max(end)));
            }
        }
        for (id, (state, reserved, end)) in latest {
            if state == "completed"
                || state == "qualified" && reserved && end.is_none_or(|t| t <= now)
            {
                ids.insert(id);
            }
        }
    }
    Ok(Some(ids))
}

pub(in crate::invoice_repository::jobs) async fn list(
    db: &mut PgConnection,
    p: Search,
) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    let key = id(&p.p_claim_id)?;
    let row = source(db, &key).await?;
    if !replaceable(db, &key, &row).await? {
        return Err(BAD);
    }
    candidates::replacements(
        db,
        text(&row, "job_id")?.into(),
        text(&row, "lecturer_id")?.into(),
        p.p_search,
    )
    .await
}

pub(in crate::invoice_repository::jobs) async fn replace(
    db: &mut PgConnection,
    p: Command,
) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let request = id(&p.p_request_id)?;
    let key = id(&p.p_claim_id)?;
    let target = id(&p.p_lecturer_id)?;
    let why = reason(&p.p_reason, 5)?;
    let payload = json!({"action":"replace_lecturer","claim_id":key,"lecturer_id":target,"terms_version":p.p_terms_version,"version":p.p_expected_job_version,"reason":why});
    request_lock(db, &request).await?;
    let row = source(db, &key).await?;
    if let Some((old, claim, state)) = dao::replay(db, dao::Receipt::Replacement, &request).await? {
        if serde_json::from_str::<Value>(&old).map_err(|_| INVALID)? != payload {
            return Err(BAD);
        }
        return Ok(json!({"claim_id":claim,"status":state}));
    }
    let teacher = text(&row, "lecturer_id")?;
    if teacher == target {
        return Err(BAD);
    }
    local_context!(&mut *db,
        "offer_id" => text(&row,"job_id")?,
        "teacher_id" => &target,
    )
    .await?;
    if crate::invoice_repository::row_dao::allocate_profile()
        .optional(&mut *db)
        .await?
        .is_none()
    {
        return Ok(status("not_eligible"));
    }
    let mut locks = [teacher, target.as_str()];
    locks.sort_unstable();
    for id in locks {
        crate::invoice_repository::context_dao::Lock::key(id)
            .acquire(&mut *db)
            .await?;
    }
    if !replaceable(db, &key, &row).await? {
        return Ok(status("unavailable"));
    }
    let old = Locked::load(db, key).await?;
    if old.version != p.p_expected_job_version {
        return Ok(status("terms_changed"));
    }
    let allowed = allowed(db, &old.job, Timestamp::now()).await?;
    if allowed.as_ref().is_some_and(|ids| !ids.contains(&target)) {
        return Ok(status("not_eligible"));
    }
    if crate::invoice_repository::row_dao::allocation_history(&request)
        .optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(BAD);
    }
    let mut tx = db.begin().await?;
    let cancellation: String = crate::invoice_repository::request_keys::fresh()?;
    old.release(&mut tx, &cancellation, why, false).await?;
    if allowed.is_some() {
        crate::invoice_repository::mutation_dao::update_handover_write_blocks(&mut tx, &old.job)
            .await?;
        crate::invoice_repository::insert_dao::handover_write_approvals(
            &mut tx, &old.job, &target, &request, why,
        )
        .await?;
    }
    let version = crate::invoice_repository::jobs::job_revision_dao::reopen(
        old.version.checked_add(2).ok_or(STALE)?,
        crate::invoice_repository::single_capacity::Source::Release
            .capacity(&mut tx, &old.job)
            .await?,
    )
    .save(&mut tx)
    .await?
    .ok_or(STALE)?;
    let result = allocate::replace(
        &mut tx,
        &old.job,
        &target,
        &request,
        p.p_terms_version,
        version,
    )
    .await?;
    if result["status"] != "confirmed" {
        tx.rollback().await?;
        return Ok(result);
    }
    let new = result["claim_id"].as_str().ok_or(INVALID)?;
    crate::invoice_repository::insert_dao::release_write_events(
        &mut tx,
        &old.claim,
        "substituted_out",
    )
    .await?;
    crate::invoice_repository::insert_dao::release_write_actions(
        &mut tx,
        &request,
        &payload.to_string(),
        new,
    )
    .await?;
    audit(
        &mut tx,
        "assignment.lecturer_replaced",
        &old.job,
        json!({"source_claim_id":old.claim,"replacement_claim_id":new}),
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}
