use super::*;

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
        let visible: bool = sqlx::query_scalar(
            "select exists(select from private.release_claims_v2 where id=$1::text::uuid)",
        )
        .bind(&key)
        .fetch_one(db)
        .await?;
        return if visible {
            Ok(json!(claim))
        } else {
            Err(DENIED)
        };
    }
    let source = Locked::load(db, key).await?;
    if source.own && short(source.first, Timestamp::now()) {
        return Err(BAD);
    }
    source.release(db, &request, why, true).await?;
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
        self.finish(db, Some(request), why, reopen).await
    }
    pub(super) async fn company_release(&self, db: &mut PgConnection, why: &str) -> Result<()> {
        self.finish(db, None, why, true).await
    }
    async fn finish(
        &self,
        db: &mut PgConnection,
        request: Option<&str>,
        why: &str,
        reopen: bool,
    ) -> Result<()> {
        if self.first <= Timestamp::now() {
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
        let n = sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_RELEASE_WRITE_JOBS,
        )
        .bind(state)
        .bind(version)
        .bind(self.version)
        .bind(retained.capacity())
        .execute(&mut *db)
        .await?;
        if n.rows_affected() != 1 {
            return Err(STALE);
        }
        self.leave(db).await?;
        sqlx::query("insert into private.release_write_events(claim_id,actor_id,event_type) values ($1::text::uuid,auth.uid(),'cancelled')")
 .bind(&self.claim).execute(&mut *db).await?;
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
            sqlx::query("insert into private.release_write_actions(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)")
 .bind(request).bind(payload.to_string()).bind(&self.claim).execute(&mut *db).await?;
        } else {
            sqlx::query("insert into private.decision_write_actions(actor_id,request_id,payload,result) values(auth.uid(),$3::text::uuid,$1::text::jsonb,$2::text::uuid)").bind(payload.to_string()).bind(&self.claim).bind(crate::invoice_repository::request_keys::fresh()?).execute(&mut *db).await?;
        }
        if !recipients.is_empty() {
            sqlx::query("update private.release_write_notices set read_at=null,created_at=$3::text::timestamptz
 where kind='job_reopened' and resource_id=$1::text::uuid and user_id=any($2::text[]::uuid[]) and created_at<transaction_timestamp()")
 .bind(&self.job).bind(&recipients).bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?;
            notify(db, "job_reopened", &self.job, &recipients).await?;
            let occupied=sqlx::query("select id from private.publication_claims where job_id=$1::text::uuid and status='confirmed' limit 50001")
 .bind(&self.job).fetch_all(&mut *db).await?.len();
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
        let lecturer_rooms=sqlx::query_as::<_,(String,Option<String>)>("select id::text,owner_id::text from private.release_write_rooms where kind='lecturer_course' order by id for update")
 .fetch_all(&mut *db).await?;
        for (room, owner) in lecturer_rooms {
            remove(db, &room).await?;
            if owner.as_ref() == Some(&self.teacher) {
                let next = crate::invoice_repository::ordered_rows::successor(db,sqlx::query(
                    "select lecturer_id::text,created_at::text,id::text from private.release_successors where room_id=$1::text::uuid",
                ).bind(&room)).await?;
                sqlx::query("update private.release_write_rooms set owner_id=$2::text::uuid where id=$1::text::uuid").bind(room).bind(next).execute(&mut *db).await?;
            }
        }
        if crate::invoice_repository::row_dao::release_write_runs()
            .optional(&mut *db)
            .await?
            .is_none()
        {
            return Ok(());
        }
        let rooms=sqlx::query_as::<_,(String,Option<String>)>("select id::text,owner_id::text from private.release_write_rooms where kind='participant_course' order by id for update")
 .fetch_all(&mut *db).await?;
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
            if sqlx::query("select room_id from private.release_write_members where room_id=$1::text::uuid and removed_at is null for update").bind(&room).fetch_optional(&mut *db).await?.is_none(){continue}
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
            sqlx::query("update private.release_write_origins set assignment=false where room_id=$1::text::uuid").bind(room).execute(&mut *db).await?;
        }
        Ok(())
    }
}
async fn remove(db: &mut PgConnection, room: &str) -> Result<()> {
    sqlx::query("update private.release_write_members set removed_at=$2::text::timestamptz where room_id=$1::text::uuid and removed_at is null").bind(room).bind(jiff::Timestamp::now().to_string()).execute(db).await?;
    Ok(())
}
