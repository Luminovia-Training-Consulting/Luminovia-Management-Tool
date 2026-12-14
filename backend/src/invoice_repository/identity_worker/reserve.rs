use super::*;

/// Creator must come from the verified company bearer session, never the
/// invitation payload. Do not expose the reservation response to the client.
pub async fn reserve_academy_company_invitation(
    tx: &mut Tx<'_>,
    installation: &str,
    creator: &str,
    request: &str,
    email: &str,
    name: &str,
    course: &str,
) -> Result<Value> {
    let db = &mut **tx;
    sqlx::query("set local time zone 'UTC'")
        .execute(&mut *db)
        .await?;
    begin(db, installation, "reserve", request).await?;
    let course = uuid(course)?;
    let creator = uuid(creator)?;
    let email = email.trim_matches(' ').to_lowercase();
    let name = name.trim_matches(' ');
    let (local, domain) = email.split_once('@').ok_or(BAD)?;
    if local.is_empty()
        || domain.contains('@')
        || !domain
            .match_indices('.')
            .any(|(i, _)| i > 0 && i + 1 < domain.len())
        || email.chars().count() > 254
        || email.chars().any(|c| c.is_whitespace() || c == '\0')
        || !(1..=120).contains(&name.chars().count())
        || name.chars().any(char::is_control)
    {
        return Err(BAD);
    }
    context(db, &creator, None, None, &email, Some(&course)).await?;
    let org:String=sqlx::query_scalar("select organisation_id::text from private.identity_course where organisation_id is not null for share").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    context(db, &creator, None, Some(&org), &email, Some(&course)).await?;
    academy::authorize(db, &creator, true, "participant").await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('academy-local-account:'||$1,0))")
        .bind(&creator)
        .execute(&mut *db)
        .await?;
    if let Some(r)=sqlx::query("select id::text,email,display_name,role,organisation_id::text,mode,company_invitation,status,user_id::text,delivery_course_bound,delivery_course_id::text,
 created_at::text,clock_timestamp()::text observed from private.identity_academy for update").fetch_optional(&mut *db).await?{
 if r.try_get::<&str,_>("email")?!=email || r.try_get::<&str,_>("display_name")?!=name || r.try_get::<&str,_>("role")?!="participant" || r.try_get::<Option<&str>,_>("organisation_id")?!=Some(org.as_str()) || r.try_get::<&str,_>("mode")?!="invite" || !r.try_get::<bool,_>("company_invitation")? || (r.try_get::<bool,_>("delivery_course_bound")? && r.try_get::<Option<&str>,_>("delivery_course_id")?!=Some(course.as_str())){return Err(CONFLICT)}
 let status=match r.try_get::<&str,_>("status")?{"reserved" if super::super::InvoiceRepository::reservation_stale(&r)?=>"cleanup","reserved"=>"in_progress",s=>s};
 let user=if status=="created"{r.try_get::<Option<&str>,_>("user_id")?}else{None};
 return Ok(json!({"creation_id":r.try_get::<&str,_>("id")?,"status":status,"user_id":user}))
 }
    let requested = json!({"status":"requested"});
    let (pending, blocked) = super::super::InvoiceRepository::invitation_limits(db, true).await?;
    if pending
        || sqlx::query("select id from private.identity_users where lower(email)=$1")
            .bind(&email)
            .fetch_optional(&mut *db)
            .await?
            .is_some()
    {
        return Ok(requested);
    }
    if blocked {
        return Err(ReadError::RateLimited);
    }
    if super::super::academy::seats::worker(db).await?.full() {
        return Ok(requested);
    }
    let id:Option<String>=sqlx::query_scalar("insert into private.identity_reserve(installation_id,actor_id,request_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id)
 select installation_id,actor,request_id,mail,$1,'participant',org,'invite',true,true,course from private.identity_scope where op='reserve'
 on conflict do nothing returning id::text").bind(name).fetch_optional(db).await?;
    Ok(match id {
        Some(id) => json!({"creation_id":id,"status":"reserved"}),
        None => requested,
    })
}
