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
    super::super::academy::seat_revision::SeatWriter::Invitation
        .advance(db)
        .await?;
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
"select id::text,user_id::text,email,display_name,role requested_role,organisation_id::text,mode,status,company_invitation,retry_of::text,created_at::text,clock_timestamp()::text observed
      from private.invite_academy_requests
      where actor_id=auth.uid()
      and request_id=$1::text::uuid for update",
).bind(&req.key).fetch_optional(&mut *db).await?{
 if !t.matches(&r,false)? || r.try_get::<&str,_>("email")?!=req.email || r.try_get::<&str,_>("mode")?!=mode || r.try_get::<bool,_>("company_invitation")? || (req.source.is_some() && r.try_get::<Option<String>,_>("retry_of")?!=req.source){return Err(CONFLICT)}
 let status=match r.try_get::<&str,_>("status")?{
 "reserved" if super::super::InvoiceRepository::reservation_stale(&r)?=>"cleanup",
 "reserved"=>"in_progress",
 s=>s};
 let user=if status=="created"{r.try_get::<Option<&str>,_>("user_id")?}else{None};
 return Ok(json!({"status":status,"creation_id":r.try_get::<&str,_>("id")?,"user_id":user}))
 }
    if let Some(org) = t.org.as_deref() {
        organisation(db, org).await?;
    }
    limits(db, mode).await?;
    let id: String = sqlx::query_scalar(if mode == "invite" {
        crate::activity_facts_sql::INVITE
    } else {
        crate::activity_facts_sql::PASSWORD
    })
    .bind(&req.key)
    .bind(&req.email)
    .bind(&t.name)
    .bind(&t.role)
    .bind(&t.org)
    .bind(course.bound)
    .bind(course.id)
    .bind(&req.source)
    .fetch_optional(db)
    .await?
    .ok_or(CONFLICT)?;
    Ok(json!({"status":"reserved","creation_id":id}))
}
async fn limits(db: &mut PgConnection, mode: &str) -> Result<()> {
    let (pending, blocked) = super::super::InvoiceRepository::invitation_limits(db, false).await?;
    if pending || taken(db).await? {
        return Err(CONFLICT);
    }
    if mode == "invite" && blocked {
        return Err(ReadError::RateLimited);
    }
    if super::super::academy::seats::signed(db).await?.full() {
        return Err(ReadError::AcademySeatLimit);
    }
    Ok(())
}

impl InvoiceRepository {
    pub(in crate::invoice_repository) fn reservation_stale(row: &PgRow) -> Result<bool> {
        use super::super::period::stamp;
        let observed = stamp(row.try_get("observed")?)?;
        let cutoff = observed
            .checked_sub(jiff::SignedDuration::from_secs(600))
            .map_err(|_| INVALID)?;
        Ok(stamp(row.try_get("created_at")?)? < cutoff)
    }

    // A threshold is reached exactly when the Nth most recent event falls
    // inside its window. Read only those timestamps from each scoped view.
    pub(in crate::invoice_repository) async fn invitation_limits(
        db: &mut PgConnection,
        worker: bool,
    ) -> Result<(bool, bool)> {
        use super::super::period::reached;
        const HOURLY_REQUESTS: i64 = 30;
        const INSTALLATION_INVITES: i64 = 20;
        const OWN_INVITES: i64 = 5;
        const INVITE_WINDOW: i64 = 15 * 60;
        macro_rules! facts {
            ($source:literal) => {
                concat!(
                    "with activity as materialized (
                        select own,destination,local_installation,mode,status,created_at from ", $source, "
                    )
                    select
                        (select created_at::text from activity a where own and created_at is not null
                            order by a.created_at desc limit 1 offset $1) as actor_request,
                        (select status from activity where destination and status in ('reserved','cleanup')
                            limit 1) as pending,
                        (select created_at::text from activity a where mode='invite' and local_installation
                            and created_at is not null order by a.created_at desc limit 1 offset $2) as installation_invite,
                        (select created_at::text from activity a where mode='invite' and own
                            and created_at is not null order by a.created_at desc limit 1 offset $3) as actor_invite,
                        (select created_at::text from activity a where mode='invite' and destination
                            and created_at is not null order by a.created_at desc limit 1) as address_invite,
                        statement_timestamp()::text as observed,clock_timestamp()::text as current_at"
                )
            };
        }
        let sql = if worker {
            facts!("private.identity_recent")
        } else {
            facts!("private.invite_academy_activity")
        };
        let row = sqlx::query(sql)
            .bind(HOURLY_REQUESTS - 1)
            .bind(INSTALLATION_INVITES - 1)
            .bind(OWN_INVITES - 1)
            .fetch_one(db)
            .await?;
        if reached(
            row.try_get("current_at")?,
            row.try_get("actor_request")?,
            60 * 60,
        )? {
            return Err(ReadError::RateLimited);
        }
        let observed = row.try_get("observed")?;
        let blocked = reached(observed, row.try_get("installation_invite")?, INVITE_WINDOW)?
            || reached(observed, row.try_get("actor_invite")?, INVITE_WINDOW)?
            || reached(observed, row.try_get("address_invite")?, INVITE_WINDOW)?;
        Ok((
            row.try_get::<Option<&str>, _>("pending")?.is_some(),
            blocked,
        ))
    }
}
