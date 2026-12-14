use super::*;

struct Course {
    bound: bool,
    id: Option<String>,
}
async fn admin(db: &mut PgConnection) -> Result<bool> {
    sqlx::query("select installation_id from private.invite_academy_pin for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("update private.invite_academy_seat set revision=revision+1 returning revision")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    actor(db).await?;
    lock(db, "academy-local-account:").await?;
    sqlx::query_scalar("select admin from private.invite_academy")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn create(db: &mut PgConnection, p: Academy) -> Result<Value> {
    let req = Request::new(db, p.p_email, p.p_request_id, None).await?;
    let t = Target::new(p.p_display_name, p.p_role, p.p_organisation_id, false)?;
    let admin = admin(db).await?;
    reserve(
        db,
        &req,
        &t,
        &p.p_mode,
        Course {
            bound: false,
            id: None,
        },
        admin,
    )
    .await
}
pub(super) async fn retry(db: &mut PgConnection, p: Retry) -> Result<Value> {
    let req = Request::new(db, p.p_email, p.p_request_id, Some(p.p_invitation_id)).await?;
    let admin = admin(db).await?;
    if !admin {
        return Err(DENIED);
    }
    let r=sqlx::query(
"select display_name,role,organisation_id::text,company_invitation,delivery_course_bound,delivery_course_id::text
      from private.invite_academy_requests
      where id=$1::text::uuid
      and mode='invite'
      and status='failed'
      and delivery_rejected
      and user_id is null for update",
).bind(&req.source).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let t = Target::new(
        r.try_get("display_name")?,
        r.try_get("role")?,
        r.try_get("organisation_id")?,
        false,
    )?;
    let course = Course {
        bound: r.try_get("delivery_course_bound")?,
        id: r.try_get("delivery_course_id")?,
    };
    if course.bound || r.try_get::<bool, _>("company_invitation")? {
        scope(db, t.org.as_deref().ok_or(DENIED)?).await?;
        sqlx::query(
            "select id from private.invite_academy_course where id=$1::text::uuid for share",
        )
        .bind(course.id.as_deref().ok_or(DENIED)?)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    }
    if sqlx::query(
        "select 1
      from private.invite_academy_requests
      where retry_of=$1::text::uuid
      and (actor_id,request_id,email) is distinct
      from (auth.uid(),$2::text::uuid,$3::text)",
    )
    .bind(&req.source)
    .bind(&req.key)
    .bind(&req.email)
    .fetch_optional(&mut *db)
    .await?
    .is_some()
    {
        return Err(CONFLICT);
    }
    let mut result = reserve(db, &req, &t, "invite", course, admin).await?;
    result
        .as_object_mut()
        .ok_or(INVALID)?
        .extend(t.receipt(&req.email).as_object().ok_or(INVALID)?.clone());
    Ok(result)
}
async fn reserve(
    db: &mut PgConnection,
    req: &Request,
    t: &Target,
    mode: &str,
    course: Course,
    admin: bool,
) -> Result<Value> {
    if matches!(t.role.as_str(), "management" | "client") && !admin {
        return Err(DENIED);
    }
    if !matches!(
        t.role.as_str(),
        "management" | "client" | "participant" | "lecturer"
    ) || matches!(t.role.as_str(), "participant" | "client") != t.org.is_some()
        || !matches!(mode, "password" | "invite")
        || t.name.chars().any(char::is_control)
    {
        return Err(BAD);
    }
    if let Some(r)=sqlx::query(
"select id::text,user_id::text,email,display_name,role requested_role,organisation_id::text,mode,status,company_invitation,retry_of::text,created_at<clock_timestamp()-interval '10 minutes' stale
      from private.invite_academy_requests
      where actor_id=auth.uid()
      and request_id=$1::text::uuid for update",
).bind(&req.key).fetch_optional(&mut *db).await?{
 if !t.matches(&r,false)? || r.try_get::<&str,_>("email")?!=req.email || r.try_get::<&str,_>("mode")?!=mode || r.try_get::<bool,_>("company_invitation")? || (req.source.is_some() && r.try_get::<Option<String>,_>("retry_of")?!=req.source){return Err(CONFLICT)}
 let status=match r.try_get::<&str,_>("status")?{
 "reserved" if r.try_get::<bool,_>("stale")?=>"cleanup",
 "reserved"=>"in_progress",
 s=>s};
 let user=if status=="created"{r.try_get::<Option<&str>,_>("user_id")?}else{None};
 return Ok(json!({"status":status,"creation_id":r.try_get::<&str,_>("id")?,"user_id":user}))
 }
    if let Some(org) = t.org.as_deref() {
        organisation(db, org).await?;
    }
    limits(db, mode).await?;
    let id:String=sqlx::query_scalar(
"insert into private.invite_academy_requests(installation_id,actor_id,request_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id,retry_of)

      select installation_id,id,$1::text::uuid,$2,$3,$4,$5::text::uuid,$6,false,$7,$8::text::uuid,$9::text::uuid
      from private.invite_academy
      where true
      on conflict do nothing
      returning id::text",
)
 .bind(&req.key).bind(&req.email).bind(&t.name).bind(&t.role).bind(&t.org).bind(mode).bind(course.bound).bind(course.id).bind(&req.source).fetch_optional(db).await?.ok_or(CONFLICT)?;
    Ok(json!({"status":"reserved","creation_id":id}))
}
async fn limits(db: &mut PgConnection, mode: &str) -> Result<()> {
    let r = sqlx::query(
        "select count(*) filter(where own
      and created_at>clock_timestamp()-interval '1 hour') recent,
 count(*) filter(where destination
      and status in('reserved','cleanup')) pending,
 count(*) filter(where mode='invite'
      and local_installation
      and created_at>statement_timestamp()-interval '15 minutes') sent,
 count(*) filter(where mode='invite'
      and own
      and created_at>statement_timestamp()-interval '15 minutes') mine,
 count(*) filter(where mode='invite'
      and destination
      and created_at>statement_timestamp()-interval '15 minutes') address

      from private.invite_academy_activity",
    )
    .fetch_one(&mut *db)
    .await?;
    let count = |field: &str| r.try_get::<i64, _>(field);
    if count("recent")? >= 30 {
        return Err(ReadError::RateLimited);
    }
    if count("pending")? > 0 || taken(db).await? {
        return Err(CONFLICT);
    }
    if mode == "invite" && (count("sent")? >= 20 || count("mine")? >= 5 || count("address")? > 0) {
        return Err(ReadError::RateLimited);
    }
    let seats = sqlx::query("select occupied,seat_limit from private.academy_seat_usage")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    if seats.try_get::<i64, _>("occupied")?
        >= seats
            .try_get::<Option<i64>, _>("seat_limit")?
            .ok_or(DENIED)?
    {
        return Err(ReadError::AcademySeatLimit);
    }
    Ok(())
}
