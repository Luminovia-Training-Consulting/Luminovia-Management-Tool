use super::*;

async fn replay(db: &mut PgConnection, req: &str, payload: &Value) -> Result<Option<Value>> {
    request_lock(db, req).await?;
    let prior = sqlx::query_as::<_, (String, String, String)>(
        "select c.payload::text,i.id::text,i.status from private.release_write_commands c
 join private.release_items i on i.id=c.withdrawal_id where c.request_id=$1::text::uuid",
    )
    .bind(req)
    .fetch_optional(db)
    .await?;
    let Some((old, key, state)) = prior else {
        return Ok(None);
    };
    if serde_json::from_str::<Value>(&old).map_err(|_| INVALID)? != *payload {
        return Err(BAD);
    }
    Ok(Some(json!({"id":key,"status":state})))
}
async fn receipt(
    db: &mut PgConnection,
    req: &str,
    payload: &Value,
    key: &str,
    state: &str,
) -> Result<Value> {
    sqlx::query("insert into private.release_write_commands(actor_id,request_id,payload,withdrawal_id) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)")
 .bind(req).bind(payload.to_string()).bind(key).execute(db).await?;
    Ok(json!({"id":key,"status":state}))
}

impl Locked {
    async fn decision(
        &self,
        db: &mut PgConnection,
        key: &str,
        state: &str,
        managers: bool,
    ) -> Result<()> {
        audit(
            db,
            &format!("assignment.withdrawal_{state}"),
            key,
            json!({"claim_id":self.claim,"job_id":self.job}),
        )
        .await?;
        let mut ids = if managers {
            bounded(sqlx::query_scalar("select id::text from private.release_managers where id<>auth.uid() limit 50001").fetch_all(&mut *db).await?)?
        } else {
            Vec::new()
        };
        ids.push(self.teacher.clone());
        let event = if state == "pending" {
            "requested"
        } else {
            state
        };
        notify(db, &format!("assignment_withdrawal_{event}"), key, &ids).await
    }
}

pub(in crate::invoice_repository::jobs) async fn withdraw(
    db: &mut PgConnection,
    p: Request,
) -> Result<Value> {
    authorize(db, Scope::Teacher, true).await?;
    let req = id(&p.p_request_id)?;
    let claim = id(&p.p_claim_id)?;
    let why = reason(p.p_reason.as_deref().unwrap_or_default(), 0)?;
    let payload = json!({"action":"request","claim_id":claim,"reason":why});
    if let Some(response) = replay(db, &req, &payload).await? {
        return Ok(response);
    }
    let source = Locked::load(db, claim).await?;
    if !source.own {
        return Err(DENIED);
    }
    let review = short(source.first, Timestamp::now());
    if review && why.chars().count() < 5 {
        return Err(BAD);
    }
    if let Some((key, existing)) = sqlx::query_as::<_, (String, String)>(
        "select id::text,reason from private.release_write_items where status='pending' for update",
    )
    .fetch_optional(&mut *db)
    .await?
    {
        if existing != why {
            return Err(BAD);
        }
        return receipt(db, &req, &payload, &key, "pending").await;
    }
    let state = if review { "pending" } else { "withdrawn" };
    let resolved = (!review).then(|| Timestamp::now().to_string());
    let key: String = sqlx::query_scalar(
        "insert into private.release_write_items(claim_id,lecturer_id,status,reason,resolved_at)
 values($1::text::uuid,auth.uid(),$2,$3,$4::text::timestamptz) returning id::text",
    )
    .bind(&source.claim)
    .bind(state)
    .bind(why)
    .bind(resolved)
    .fetch_one(&mut *db)
    .await?;
    if !review {
        source
            .release(db, &req, &format!("Lecturer withdrawal: {key}"), true)
            .await?;
    }
    source.decision(db, &key, state, true).await?;
    receipt(db, &req, &payload, &key, state).await
}
pub(in crate::invoice_repository::jobs) async fn review(
    db: &mut PgConnection,
    p: Review,
) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let req = id(&p.p_request_id)?;
    let key = id(&p.p_withdrawal_id)?;
    let why = reason(&p.p_reason, 5)?;
    let payload = json!({"action":"review","withdrawal_id":key,"approve":p.p_approve,"reason":why});
    if let Some(response) = replay(db, &req, &payload).await? {
        return Ok(response);
    }
    let claim: String = sqlx::query_scalar(
        "select claim_id::text from private.release_items where id=$1::text::uuid and not own",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let source = Locked::load(db, claim).await?;
    if source.own {
        return Err(DENIED);
    }
    let state = if p.p_approve { "approved" } else { "rejected" };
    // Mark the decision under the same lock before cancelling. A cancellation
    // only supersedes pending requests, so this decision stays authoritative.
    let n=sqlx::query("update private.release_write_items set status=$2,review_reason=$3,reviewed_by=auth.uid(),resolved_at=clock_timestamp()
 where id=$1::text::uuid and status='pending' and lecturer_id<>auth.uid()").bind(&key).bind(state).bind(why).execute(&mut *db).await?;
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    if p.p_approve {
        source
            .release(db, &req, &format!("Approved withdrawal: {key}"), true)
            .await?;
    }
    source.decision(db, &key, state, false).await?;
    receipt(db, &req, &payload, &key, state).await
}
