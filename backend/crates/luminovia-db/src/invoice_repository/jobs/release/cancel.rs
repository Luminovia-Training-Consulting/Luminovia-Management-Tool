use super::*;
use crate::invoice_repository::single_capacity::SourceExt as _;

mod wire_read_dao;

pub(in crate::invoice_repository::jobs) async fn cancel(
    db: &mut PgConnection,
    p: Request,
) -> Result<Value> {
    authorize(db, Scope::Either, true).await?;
    let request = id(&p.p_request_id)?;
    let key = id(&p.p_claim_id)?;
    let why = reason(p.p_reason.as_deref().unwrap_or_default(), 5)?;
    request_lock(db, &request).await?;
    let payload = json!({"action":"cancel","claim_id":key,"reason":why});
    if let Some((old, claim)) =
        crate::invoice_repository::projection_dao::release_write_actions_for_request_id(&request)
            .record_optional::<(String, String)>(&mut *db)
            .await?
    {
        if serde_json::from_str::<Value>(&old).map_err(|_| INVALID)? != payload {
            return Err(BAD);
        }
        let visible = wire_read_dao::visible(db, &key).await?;
        return if visible {
            Ok(json!(claim))
        } else {
            Err(DENIED)
        };
    }
    let source = Locked::load_allow_started(db, key).await?;
    if source.own && (source.first <= Timestamp::now() || short(source.first, Timestamp::now())) {
        return Err(BAD);
    }
    source
        .finish(db, Some(&request), why, true, !source.own)
        .await?;
    Ok(Value::String(source.claim))
}
impl Locked {
    pub(super) async fn release(
        &self,
        db: &mut PgConnection,
        request: &str,
        why: &str,
        reopen: bool,
    ) -> Result<()> {
        self.finish(db, Some(request), why, reopen, false).await
    }
    pub(super) async fn company_release(&self, db: &mut PgConnection, why: &str) -> Result<()> {
        self.finish(db, None, why, true, true).await
    }
    async fn finish(
        &self,
        db: &mut PgConnection,
        request: Option<&str>,
        why: &str,
        reopen: bool,
        allow_started: bool,
    ) -> Result<()> {
        if !allow_started && self.first <= Timestamp::now() {
            return Err(BAD);
        }
        close_assignment(db, &self.claim).await?;
        let other_draft: bool = crate::invoice_repository::projection_dao::release_facts()
            .scalar_one(&mut *db)
            .await?;
        // Never expose an unpublished draft as a side effect of a cancellation.
        let recipients = if reopen && matches!(self.state.as_str(), "published" | "filled") {
            candidates::reopen(db, &self.job).await?
        } else {
            Vec::new()
        };
        let public = matches!(self.state.as_str(), "published" | "filled");
        let state = if request.is_none() && !public {
            &self.state
        } else if !recipients.is_empty() || request.is_none() {
            "published"
        } else if self.state == "archived" || other_draft {
            "archived"
        } else {
            "draft"
        };
        let retained = crate::invoice_repository::single_capacity::Source::Release
            .retained(db, &self.job)
            .await?;
        let state = retained.state(&self.state, state);
        let version = self.version.checked_add(1).ok_or(STALE)?;
        local_context!(&mut *db, "offer_revision" => "rust-v1").await?;
        if crate::invoice_repository::jobs::job_revision_dao::release(
            Some(state),
            version,
            self.version,
            retained.capacity(),
        )
        .apply(db)
        .await?
            != 1
        {
            return Err(STALE);
        }
        self.leave(db).await?;
        crate::invoice_repository::insert_dao::release_write_events(db, &self.claim, "cancelled")
            .await?;
        audit(
            db,
            "claim.cancelled",
            &self.claim,
            json!({"job_id":self.job,"reason":why}),
        )
        .await?;
        notify(
            db,
            "claim_cancelled",
            &self.claim,
            std::slice::from_ref(&self.teacher),
        )
        .await?;
        let payload = json!({"action":"cancel","claim_id":self.claim,"reason":why});
        if let Some(request) = request {
            crate::invoice_repository::insert_dao::release_write_actions(
                &mut *db,
                request,
                &payload.to_string(),
                &self.claim,
            )
            .await?;
        } else {
            crate::invoice_repository::insert_dao::decision_write_actions(
                &mut *db,
                &payload.to_string(),
                &self.claim,
                &crate::invoice_repository::request_keys::fresh()?,
            )
            .await?;
        }
        if !recipients.is_empty() {
            dao::reopen_notices(
                db,
                &self.job,
                &recipients,
                jiff::Timestamp::now().to_string(),
            )
            .await?;
            notify(db, "job_reopened", &self.job, &recipients).await?;
            let occupied = wire_read_dao::occupied(&mut *db, &self.job).await?;
            audit(
                db,
                "job.reopened_after_assignment_release",
                &self.job,
                json!({"claim_id":self.claim,"available_positions":retained.capacity().saturating_sub(occupied as i32).max(0)}),
            )
            .await?;
        }
        Ok(())
    }
    pub(super) async fn leave(&self, db: &mut PgConnection) -> Result<()> {
        let lecturer_rooms = dao::rooms(db, dao::Rooms::Lecturer).await?;
        let lecturer_ids: Vec<String> = lecturer_rooms
            .iter()
            .map(|(room, _)| room.clone())
            .collect();
        wire_read_dao::remove_many(db, &lecturer_ids, jiff::Timestamp::now().to_string()).await?;
        for (room, owner) in lecturer_rooms {
            if owner.as_ref() == Some(&self.teacher) {
                let next = dao::successor(db, &room).await?;
                ownership_dao::owner(&mut *db, &room, next).await?;
            }
        }
        if crate::invoice_repository::row_dao::release_write_runs()
            .optional(&mut *db)
            .await?
            .is_none()
        {
            return Ok(());
        }
        let rooms = dao::rooms(db, dao::Rooms::Participant).await?;
        if rooms.is_empty() {
            return Ok(());
        }
        let (teaches, enrolled): (bool, bool) =
            crate::invoice_repository::projection_dao::release_facts_by_teaches()
                .record_one(&mut *db)
                .await?;
        if teaches || enrolled {
            return Ok(());
        }
        for (room, owner) in rooms {
            if !dao::active_member(db, &room).await? {
                continue;
            }
            let (manual, unknown, assignment): (bool, bool, bool) =
                crate::invoice_repository::projection_dao::release_write_origins_for_room_id(&room)
                    .record_optional(&mut *db)
                    .await?
                    .ok_or(STALE)?;
            if manual {
                continue;
            }
            if unknown || !assignment || owner.as_ref() == Some(&self.teacher) {
                return Err(STALE);
            }
            remove(db, &room).await?;
            ownership_dao::clear_assignment(&mut *db, &room).await?;
        }
        Ok(())
    }
}
async fn remove(db: &mut PgConnection, room: &str) -> Result<()> {
    wire_read_dao::remove(db, room, jiff::Timestamp::now().to_string()).await?;
    Ok(())
}
