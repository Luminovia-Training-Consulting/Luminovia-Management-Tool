use super::*;
use crate::invoice_repository::period as clock;

pub(super) async fn check(db: &mut PgConnection, org: &str, class: Option<&str>) -> Result<()> {
    scope(db, org).await?;
    sqlx::query("select enabled from private.invite_lock_platform for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    organisation(db, org).await?;
    if let Some(id) = class {
        sqlx::query(
            "select id from private.invite_lock_class where id=$1::text::uuid for key share",
        )
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    }
    Ok(())
}

pub(super) async fn company(db: &mut PgConnection, p: Company) -> Result<Value> {
    let req = Request::new(db, p.p_email, p.p_request_id, None).await?;
    let t = Target::new(
        p.p_display_name,
        "participant".into(),
        Some(p.p_organisation_id),
        false,
    )?;
    dispatch(db, &req, &t, None, false).await
}
pub(super) async fn class(db: &mut PgConnection, p: Participant) -> Result<Value> {
    let req = Request::new(db, p.p_email, p.p_request_id, None).await?;
    let t = Target::new(
        p.p_display_name,
        "participant".into(),
        Some(p.p_organisation_id),
        false,
    )?;
    let class = optional(p.p_class_id)?;
    dispatch(db, &req, &t, class.as_deref(), true).await
}
pub(super) async fn retry(db: &mut PgConnection, req: &Request, t: &Target) -> Result<Value> {
    let org = t.org.as_deref().ok_or(DENIED)?;
    scope(db, org).await?;
    sqlx::query("select organisation_id from private.invite_lock_premium for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let rs = sqlx::query(
        "select class_id::text,delivery_class_bound,status
      from private.invite_lock_dispatch limit 2 for share",
    )
    .fetch_all(&mut *db)
    .await?;
    let [r] = rs.as_slice() else {
        return Err(DENIED);
    };
    let class = r.try_get::<Option<&str>, _>("class_id")?;
    if r.try_get::<&str, _>("status")? != "failed"
        || (r.try_get::<bool, _>("delivery_class_bound")? && class.is_none())
    {
        return Err(DENIED);
    }
    dispatch(db, req, t, class, true).await
}
async fn dispatch(
    db: &mut PgConnection,
    req: &Request,
    t: &Target,
    class: Option<&str>,
    bound: bool,
) -> Result<Value> {
    let org = t.org.as_deref().ok_or(BAD)?;
    check(db, org, class).await?;
    lock(db, "company-participant-invite:").await?;
    if let Some(r) = sqlx::query(
        "select id::text,email,display_name,organisation_id::text,class_id::text
      from private.invite_dispatch
      where request_id=$1::text::uuid",
    )
    .bind(&req.key)
    .fetch_optional(&mut *db)
    .await?
    {
        if req.source.is_some() {
            return Ok(json!({"status":"idempotency_conflict"}));
        }
        if r.try_get::<&str, _>("email")? != req.email
            || r.try_get::<&str, _>("display_name")? != t.name
            || r.try_get::<&str, _>("organisation_id")? != org
            || (bound && r.try_get::<Option<&str>, _>("class_id")? != class)
        {
            return Err(CONFLICT);
        }
        return Ok(json!({"status":"requested","request_id":r.try_get::<&str,_>("id")?}));
    }
    let limited = crate::invoice_repository::quota::reached(
        db,
        sqlx::query(
            "select 1
      from private.invite_dispatch
      where created_at>$1::text::timestamptz limit 1 offset $2",
        )
        .bind(clock::deadline(jiff::Timestamp::now(), -900)?),
        5,
    )
    .await?;
    let invitation = if limited || taken(db).await? {
        None
    } else {
        internal::insert(db, req, t).await?
    };
    if req.source.is_some() && invitation.is_none() {
        return Ok(json!({"status":"idempotency_conflict"}));
    }
    let id: String = sqlx::query_scalar(if invitation.is_some() {
        crate::activity_facts_sql::DISPATCH
    } else {
        crate::activity_facts_sql::DUPLICATE
    })
    .bind(&req.key)
    .bind(&req.email)
    .bind(&t.name)
    .bind(org)
    .bind(invitation.as_deref())
    .bind(class)
    .bind(class.is_some())
    .fetch_one(&mut *db)
    .await?;
    if invitation.is_some() {
        sqlx::query(crate::admin_activity::INVITE_AUDIT_COMPANY_PARTICIPANT_INVITATION_RESERVED)
            .bind(&id)
            .bind(json!({"organisation_id":org}).to_string())
            .execute(db)
            .await?;
    }
    if req.source.is_some() {
        Ok(json!({"status":"reserved","invitation_id":invitation,"dispatch_id":id}))
    } else {
        Ok(json!({"status":"requested","request_id":id}))
    }
}
