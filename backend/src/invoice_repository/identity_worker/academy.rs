use super::*;
use crate::invoice_repository::period as clock;

pub(super) async fn authorize(
    db: &mut PgConnection,
    actor: &str,
    company_invitation: bool,
    role: &str,
) -> Result<()> {
    let licence = sqlx::query(
        "select licensed,installed,starts_at::text,expires_at::text,
        statement_timestamp()::text observed from private.identity_licence",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let observed = clock::stamp(licence.try_get("observed")?)?;
    if licence.try_get::<Option<&str>, _>("licensed")?
        != Some(licence.try_get::<&str, _>("installed")?)
        || observed < clock::stamp(licence.try_get("starts_at")?)?
        || observed >= clock::stamp(licence.try_get("expires_at")?)?
    {
        return Err(DENIED);
    }
    if company_invitation {
        company(db).await?;
    }
    let a = Authority::lock(db, actor).await?;
    sqlx::query("select id from private.identity_users where id=$1::text::uuid and email_confirmed_at is not null for share").bind(actor).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if company_invitation {
        if role != "participant"
            || !a.client(db, actor).await?
            || sqlx::query("select pending from private.identity_setup")
                .fetch_optional(db)
                .await?
                .is_some()
        {
            return Err(DENIED);
        }
    } else if !a.permissions.iter().any(|(r, p)| {
        p == "courses.manage"
            && (r == "admin" || r == "management" && !matches!(role, "client" | "management"))
    }) {
        return Err(DENIED);
    }
    Ok(())
}
pub async fn academy_reject_invitation_delivery(
    tx: &mut Tx<'_>,
    installation: &str,
    creation: &str,
) -> Result<bool> {
    let db = &mut **tx;
    begin(db, installation, "reject", creation).await?;
    let email:Option<String>=sqlx::query_scalar("select email from private.identity_academy where mode='invite' and status='reserved' and user_id is null for update").fetch_optional(&mut *db).await?;
    let Some(email) = email else { return Ok(false) };
    sqlx::query("select set_config('luminovia.identity_mail',$1,true)")
        .bind(&email)
        .execute(&mut *db)
        .await?;
    if sqlx::query("select 1 from private.identity_users where lower(email)=$1")
        .bind(&email)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Ok(false);
    }
    Ok(sqlx::query(crate::worker_transitions::REJECTED)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
async fn fail(db: &mut PgConnection) -> Result<Value> {
    if sqlx::query(crate::worker_transitions::FAILED)
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(CONFLICT);
    }
    Ok(json!({"status":"failed"}))
}
pub async fn finish_academy_account(
    tx: &mut Tx<'_>,
    installation: &str,
    creation: &str,
    user: Option<&str>,
    decision: &str,
) -> Result<Value> {
    if !matches!(decision, "complete" | "cleanup" | "discard") {
        return Err(BAD);
    }
    let db = &mut **tx;
    let creation = begin(db, installation, "academy", creation).await?;
    let user = user.map(uuid).transpose()?;
    let r=sqlx::query("select actor_id::text,user_id::text,email,display_name,role,organisation_id::text,mode,status,company_invitation,delivery_course_bound,delivery_course_id::text,
 created_at::text,clock_timestamp()::text as observed from private.identity_academy for update").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let actor = r.try_get::<&str, _>("actor_id")?;
    let stored = r.try_get::<Option<&str>, _>("user_id")?;
    let role = r.try_get::<&str, _>("role")?;
    let org = r.try_get::<Option<&str>, _>("organisation_id")?;
    let email = r.try_get::<&str, _>("email")?;
    let status = r.try_get::<&str, _>("status")?;
    let course = r.try_get::<Option<&str>, _>("delivery_course_id")?;
    context(db, actor, user.as_deref().or(stored), org, email, course).await?;
    if decision == "complete" {
        authorize(db, actor, r.try_get("company_invitation")?, role).await?;
        if status == "reserved" && r.try_get::<bool, _>("delivery_course_bound")? {
            sqlx::query("select id from private.identity_course where organisation_id=$1::text::uuid for share").bind(org).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        }
    }
    if status == "created" {
        if decision == "complete" && stored != user.as_deref() {
            return Err(DENIED);
        }
        return Ok(json!({"status":"created","user_id":stored}));
    }
    if decision == "discard" {
        if status != "cleanup"
            || stored != user.as_deref()
            || sqlx::query("select id from private.identity_users where id=$1::text::uuid")
                .bind(&user)
                .fetch_optional(&mut *db)
                .await?
                .is_some()
        {
            return Err(DENIED);
        }
        return fail(db).await;
    }
    if decision == "cleanup" && status == "failed" {
        return Ok(json!({"status":"failed"}));
    }
    if (decision == "complete" && (user.is_none() || status != "reserved"))
        || !matches!(status, "reserved" | "cleanup")
    {
        return Err(DENIED);
    }
    let targets=sqlx::query("select u.id::text,u.email_confirmed_at is not null confirmed from private.identity_users u cross join private.identity_academy a
 where ($1::text::uuid is null or u.id=$1::text::uuid) and (a.user_id is null or a.user_id=u.id)
 and lower(u.email)=a.email and u.created_at>=a.created_at limit 2 for update of u").bind(&user).fetch_all(&mut *db).await?;
    if targets.is_empty() && decision == "cleanup" && user.is_none() {
        if status == "reserved" && !super::super::InvoiceRepository::reservation_stale(&r)? {
            return Ok(json!({"status":"in_progress"}));
        }
        return fail(db).await;
    }
    let [target] = targets.as_slice() else {
        return Err(DENIED);
    };
    let id = target.try_get::<&str, _>("id")?;
    if actor == id {
        return Err(DENIED);
    }
    context(db, actor, Some(id), org, email, course).await?;
    let profile = sqlx::query_scalar::<_, bool>(
        "select active from private.identity_profile where id=$1::text::uuid for update",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?;
    if !roles(db, id).await?.is_empty() {
        return Err(DENIED);
    }
    if decision == "cleanup" {
        if sqlx::query(
            "update private.identity_academy set status='cleanup',user_id=$1::text::uuid",
        )
        .bind(id)
        .execute(db)
        .await?
        .rows_affected()
            != 1
        {
            return Err(CONFLICT);
        }
        return Ok(json!({"status":"cleanup","user_id":id}));
    }
    let mode = r.try_get::<&str, _>("mode")?;
    if profile == Some(false)
        || (mode == "password" && !target.try_get::<bool, _>("confirmed")?)
        || !matches!(role, "client" | "participant" | "management" | "lecturer")
        || matches!(role, "client" | "participant") != org.is_some()
    {
        return Err(DENIED);
    }
    if profile.is_none() {
        provision::create(db, id, DENIED).await?;
    }
    assign(db, id, r.try_get("display_name")?, role, org).await?;
    if role == "participant" {
        placement::academy(db, actor, id, org.ok_or(DENIED)?, &creation).await?;
    }
    if sqlx::query(crate::worker_transitions::CREATED)
        .bind(id)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(CONFLICT);
    }
    audit(
        db,
        actor,
        "academy.account.created",
        id,
        json!({"role":role,"mode":mode,"organisation_id":org}),
    )
    .await?;
    Ok(json!({"status":"created","user_id":id}))
}
