use super::*;
use crate::invoice_repository::period as clock;
use sqlx::Connection;

async fn authorize(db: &mut PgConnection, t: &Target, retry: bool) -> Result<()> {
    actor(db).await?;
    let a =
        sqlx::query("select admin,management,finance,mail from private.invite_actor where manage")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let valid = match t.role.as_str() {
        "owner" => false,
        "admin" | "management" => a.try_get("admin")?,
        "senior_lecturer" | "lecturer" | "participant" | "guest" | "client" => {
            a.try_get::<bool, _>("admin")? || a.try_get::<bool, _>("management")?
        }
        _ => return Err(BAD),
    };
    if !valid || retry && !a.try_get::<bool, _>("mail")? {
        return Err(DENIED);
    }
    if let Some(org) = t.org.as_deref() {
        if t.role == "participant" && retry {
            scope(db, org).await?;
            let rows = sqlx::query(
                "select status,delivery_class_bound,has_class
      from private.invite_retry_scope limit 2",
            )
            .fetch_all(db)
            .await?;
            let [r] = rows.as_slice() else {
                return Err(DENIED);
            };
            if r.try_get::<&str, _>("status")? != "failed"
                || (r.try_get::<bool, _>("delivery_class_bound")?
                    && !r.try_get::<bool, _>("has_class")?)
            {
                return Err(DENIED);
            }
            return Ok(());
        }
        if t.role != "client" {
            return Err(BAD);
        }
        if !a.try_get::<bool, _>("finance")? {
            return Err(DENIED);
        }
        organisation(db, org).await?;
    }
    Ok(())
}
pub(super) async fn create(db: &mut PgConnection, p: Creation) -> Result<Value> {
    let req = Request::new(db, p.p_email, p.p_request_id, None).await?;
    let t = Target::new(p.p_display_name, p.p_role, p.p_organisation_id, false)?;
    creation(db, req, t, None, None).await
}
pub(super) async fn participant(db: &mut PgConnection, p: Participant) -> Result<Value> {
    let req = Request::new(db, p.p_email, p.p_request_id, None).await?;
    let t = Target::new(p.p_display_name, "participant".into(), None, false)?;
    creation(
        db,
        req,
        t,
        Some(uuid(&p.p_organisation_id)?),
        optional(p.p_class_id)?,
    )
    .await
}
async fn creation(
    db: &mut PgConnection,
    req: Request,
    t: Target,
    org: Option<String>,
    class: Option<String>,
) -> Result<Value> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('portal-user-activation',0))")
        .execute(&mut *db)
        .await?;
    authorize(db, &t, false).await?;
    if (t.role == "client") != t.org.is_some() {
        return Err(BAD);
    }
    if let Some(org) = org.as_deref() {
        company::check(db, org, class.as_deref()).await?;
    }
    if let Some(r)=sqlx::query(
"select id::text,auth_user_id::text,email,requested_role,display_name,organisation_id::text,participant_organisation_id::text,participant_class_id::text,status
      from private.invite_creation
      where request_id=$1::text::uuid for update",
).bind(&req.key).fetch_optional(&mut *db).await?{
 if !t.matches(&r,false)? || r.try_get::<&str,_>("email")?!=req.email || (org.is_some() && (r.try_get::<Option<String>,_>("participant_organisation_id")?!=org || r.try_get::<Option<String>,_>("participant_class_id")?!=class)){return Err(CONFLICT)}
 let status=match r.try_get::<&str,_>("status")?{"created"=>"created","reserved"=>"in_progress",_=>"failed"};
 return Ok(json!({"status":status,"creation_id":r.try_get::<&str,_>("id")?,"user_id":r.try_get::<Option<&str>,_>("auth_user_id")?}))
 }
    if sqlx::query(
        "select 1
      from private.invite_creation
      where created_at>$1::text::timestamptz limit 30",
    )
    .bind(clock::deadline(
        clock::stamp(
            &sqlx::query_scalar::<_, String>("select clock_timestamp()::text")
                .fetch_one(&mut *db)
                .await?,
        )?,
        -3600,
    )?)
    .fetch_all(&mut *db)
    .await?
    .len()
        >= 30
    {
        return Err(ReadError::RateLimited);
    }
    let id: String = sqlx::query_scalar(crate::activity_facts_sql::CREATE_ACCOUNT)
        .bind(&req.key)
        .bind(&req.email)
        .bind(&t.name)
        .bind(&t.role)
        .bind(&t.org)
        .bind(org)
        .bind(class)
        .fetch_one(db)
        .await?;
    Ok(json!({"status":"reserved","creation_id":id}))
}
pub(super) async fn invite(db: &mut PgConnection, p: Invitation) -> Result<Value> {
    let req = Request::new(db, p.p_email, p.p_idempotency_key, None).await?;
    let t = Target::new(p.p_display_name, p.p_role, p.p_organisation_id, true)?;
    authorize(db, &t, false).await?;
    lock(db, "invite:").await?;
    reserve(db, &req, &t).await
}
fn existing(r: &PgRow, conflict: bool) -> Result<Value> {
    let status = if conflict {
        "idempotency_conflict"
    } else {
        match r.try_get::<&str, _>("status")? {
            "sent" => "already_sent",
            "reserved" => "in_progress",
            _ => "failed",
        }
    };
    Ok(json!({"status":status,"invitation_id":r.try_get::<&str,_>("id")?}))
}
pub(super) async fn insert(
    db: &mut PgConnection,
    req: &Request,
    t: &Target,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
"insert into private.invite_reservation(actor_id,idempotency_key,email,display_name,requested_role,organisation_id,retry_of)
      values(auth.uid(),$1::text::uuid,$2,$3,$4,$5::text::uuid,$6::text::uuid)
      on conflict do nothing
      returning id::text",
).bind(&req.key).bind(&req.email).bind(&t.name).bind(&t.role).bind(&t.org).bind(&req.source).fetch_optional(db).await?)
}
async fn reserve(db: &mut PgConnection, req: &Request, t: &Target) -> Result<Value> {
    if let Some(r) = sqlx::query(
        "select id::text,email,display_name,requested_role,organisation_id::text,status
      from private.invite_previous
      where own
      and same_key",
    )
    .fetch_optional(&mut *db)
    .await?
    {
        if r.try_get::<&str, _>("email")? != req.email || !t.matches(&r, true)? {
            return Ok(json!({"status":"idempotency_conflict"}));
        }
        return existing(&r, false);
    }
    if let Some(r) = sqlx::query(
        "select id::text,requested_role,organisation_id::text,status
      from private.invite_previous
      where email=$1
      and superseded_at is null",
    )
    .bind(&req.email)
    .fetch_optional(&mut *db)
    .await?
    {
        return existing(
            &r,
            r.try_get::<&str, _>("requested_role")? != t.role
                || r.try_get::<Option<String>, _>("organisation_id")? != t.org,
        );
    }
    if sqlx::query(
        "select 1 from private.invite_recent where created_at>$1::text::timestamptz limit 5",
    )
    .bind(clock::deadline(clock::transaction_at(db).await?, -900)?)
    .fetch_all(&mut *db)
    .await?
    .len()
        >= 5
    {
        return Ok(json!({"status":"throttled"}));
    }
    let Some(id) = insert(db, req, t).await? else {
        return Ok(json!({"status":"in_progress"}));
    };
    sqlx::query(crate::admin_activity::INVITE_AUDIT_INVITATION_RESERVED)
        .bind(&id)
        .bind(json!({"role":t.role,"organisation_id":t.org}).to_string())
        .execute(db)
        .await?;
    Ok(json!({"status":"reserved","invitation_id":id}))
}
pub(super) async fn retry(db: &mut PgConnection, p: Retry) -> Result<Value> {
    let req = Request::new(db, p.p_email, p.p_request_id, Some(p.p_invitation_id)).await?;
    lock(db, "invite:").await?;
    let r=sqlx::query(
"select display_name,requested_role,organisation_id::text,superseded_at is not null superseded
      from private.invite_source for update",
).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let t = Target::new(
        r.try_get("display_name")?,
        r.try_get("requested_role")?,
        r.try_get("organisation_id")?,
        true,
    )?;
    authorize(db, &t, true).await?;
    if let Some(replacement) = sqlx::query(
        "select id::text,status,own,same_key,email from private.invite_previous where replacement",
    )
    .fetch_optional(&mut *db)
    .await?
    {
        if !replacement.try_get::<bool, _>("own")?
            || !replacement.try_get::<bool, _>("same_key")?
            || replacement.try_get::<&str, _>("email")? != req.email
        {
            return Ok(json!({"status":"idempotency_conflict"}));
        }
        return existing(&replacement, false);
    }
    if r.try_get::<bool, _>("superseded")? {
        return Ok(json!({"status":"idempotency_conflict"}));
    }
    // Restoring the previous address on non-success is part of the retry contract.
    let mut tx = db.begin().await?;
    if sqlx::query(
        "update private.invite_source set superseded_at=clock_timestamp()
      where superseded_at is null",
    )
    .execute(&mut *tx)
    .await?
    .rows_affected()
        != 1
    {
        return Err(CONFLICT);
    }
    let mut result = if t.role == "participant" && t.org.is_some() {
        company::retry(&mut tx, &req, &t).await?
    } else {
        reserve(&mut tx, &req, &t).await?
    };
    if result["status"] != "reserved" {
        tx.rollback().await?;
        return Ok(result);
    }
    tx.commit().await?;
    result
        .as_object_mut()
        .ok_or(INVALID)?
        .extend(t.receipt(&req.email).as_object().ok_or(INVALID)?.clone());
    Ok(result)
}
