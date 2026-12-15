use super::*;
use crate::invoice_repository::role_authority::rank;
fn authorize(a: &Authority, role: &str, org: Option<&str>, existing: &[String]) -> Result<()> {
    let authority = a.roles.iter().map(|r| rank(r)).max().unwrap_or_default();
    let target = rank(role);
    if target == 0
        || !a.has("users.roles.manage")
        || (authority <= target && !(role == "admin" && authority == 3))
        || existing.iter().any(|r| rank(r) >= authority)
        || (org.is_some() && (role != "client" || !a.has("finance.gross.read")))
    {
        return Err(DENIED);
    }
    if role == "client"
        && existing
            .iter()
            .any(|r| matches!(r.as_str(), "management" | "lecturer" | "senior_lecturer"))
    {
        return Err(BAD);
    }
    Ok(())
}
async fn identity(db: &mut PgConnection, user: &str, email: &str) -> Result<(Vec<String>, bool)> {
    // Lock the addressed Auth row before comparing the reserved normalized email.
    let address = sqlx::query_scalar::<_, Option<String>>(
        "select email::text from private.identity_users where id=$1::text::uuid for update",
    )
    .bind(user)
    .fetch_optional(&mut *db)
    .await?
    .flatten()
    .ok_or(BAD)?;
    if address.to_lowercase() != email {
        return Err(BAD);
    }
    let has_profile =
        sqlx::query("select id from private.identity_profile where id=$1::text::uuid for update")
            .bind(user)
            .fetch_optional(&mut *db)
            .await?
            .is_some();
    Ok((roles(db, user).await?, has_profile))
}
pub async fn complete_account_creation(
    tx: &mut Tx<'_>,
    installation: &str,
    creation: &str,
    user: Option<&str>,
    success: bool,
) -> Result<()> {
    let db = &mut **tx;
    begin(db, installation, "creation", creation).await?;
    let r=sqlx::query("select actor_id::text,email,display_name,requested_role,organisation_id::text,participant_organisation_id::text,participant_class_id::text
 from private.identity_creation where status='reserved' for update").fetch_optional(&mut *db).await?.ok_or(BAD)?;
    if !success {
        let failed = sqlx::query(crate::worker_transitions::CREATE_FAILED)
            .execute(db)
            .await?;
        if failed.rows_affected() != 1 {
            return Err(CONFLICT);
        }
        return Ok(());
    }
    let user = uuid(user.ok_or(DENIED)?)?;
    let actor = r.try_get::<&str, _>("actor_id")?;
    let role = r.try_get::<&str, _>("requested_role")?;
    let org = r.try_get::<Option<&str>, _>("organisation_id")?;
    let placement = r.try_get::<Option<&str>, _>("participant_organisation_id")?;
    context(db, actor, Some(&user), org.or(placement), "", None).await?;
    let authority = Authority::lock(db, actor).await?;
    authorize(&authority, role, org, &[])?;
    let (existing, has_profile) = identity(db, &user, r.try_get("email")?).await?;
    if !existing.is_empty() {
        return Err(BAD);
    }
    if !has_profile {
        provision::create(db, &user, BAD).await?;
    }
    assign(db, &user, r.try_get("display_name")?, role, org).await?;
    if let Some(company) = placement {
        if role != "participant"
            || org.is_some()
            || actor == user
            || !authority.has("courses.manage")
        {
            return Err(DENIED);
        }
        placement::managed(
            db,
            actor,
            &user,
            company,
            r.try_get("participant_class_id")?,
        )
        .await?;
    }
    if sqlx::query("update private.identity_creation set status='created',auth_user_id=$1::text::uuid where status='reserved'").bind(&user).execute(&mut *db).await?.rows_affected()!=1{return Err(CONFLICT)}
    audit(
        db,
        actor,
        "account.created",
        &user,
        json!({"role":role,"organisation_id":org}),
    )
    .await
}
pub async fn complete_account_invitation(
    tx: &mut Tx<'_>,
    installation: &str,
    invitation: &str,
    user: Option<&str>,
    name: Option<&str>,
    success: bool,
) -> Result<()> {
    complete(tx, installation, invitation, user, name, success, false).await
}
pub async fn complete_invitation_delivery_failure(
    tx: &mut Tx<'_>,
    installation: &str,
    invitation: &str,
    definite_rejection: bool,
) -> Result<()> {
    complete(
        tx,
        installation,
        invitation,
        None,
        None,
        false,
        definite_rejection,
    )
    .await
}
async fn complete(
    tx: &mut Tx<'_>,
    installation: &str,
    invitation: &str,
    user: Option<&str>,
    name: Option<&str>,
    success: bool,
    rejected: bool,
) -> Result<()> {
    let db = &mut **tx;
    let id = begin(db, installation, "invitation", invitation).await?;
    let user = user.map(uuid).transpose()?;
    let r=sqlx::query("select actor_id::text,email,requested_role,display_name,organisation_id::text from private.identity_invitation where status='reserved' for update").fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let actor = r.try_get::<&str, _>("actor_id")?;
    let role = r.try_get::<&str, _>("requested_role")?;
    let org = r.try_get::<Option<&str>, _>("organisation_id")?;
    context(db, actor, user.as_deref(), org, "", None).await?;
    if success {
        let target = user.as_deref().ok_or(BAD)?;
        let a = Authority::lock(db, actor).await?;
        let (existing, has_profile) = identity(db, target, r.try_get("email")?).await?;
        let display = r
            .try_get::<Option<&str>, _>("display_name")?
            .filter(|s| !s.is_empty())
            .or(name)
            .unwrap_or_default()
            .chars()
            .take(120)
            .collect::<String>();
        let participant_company = org.filter(|_| role == "participant");
        if participant_company.is_some() {
            if existing.iter().any(|r| r != "participant") {
                return Err(BAD);
            }
            platform(db).await?;
            if !(a.has("courses.manage")
                || a.has("organisations.manage")
                || a.client(db, actor).await?)
            {
                return Err(DENIED);
            }
        } else {
            authorize(&a, role, org, &existing)?;
        }
        if !has_profile {
            provision::create(db, target, BAD).await?;
        }
        assign(db, target, &display, role, org).await?;
        if let Some(company) = participant_company {
            placement::invited(db, actor, target, company, &id).await?;
        }
    }
    if sqlx::query(crate::worker_transitions::INVITED)
        .bind(if success { "sent" } else { "failed" })
        .bind(user)
        .bind(rejected)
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
        if success {
            "invitation.sent"
        } else {
            "invitation.failed"
        },
        &id,
        json!({"role":role,"organisation_id":org}),
    )
    .await
}
pub async fn claim_company_participant_invitation(
    tx: &mut Tx<'_>,
    installation: &str,
    request: &str,
) -> Result<Value> {
    let db = &mut **tx;
    let request = begin(db, installation, "claim", request).await?;
    let Some(d)=sqlx::query("select organisation_id::text,invitation_id::text from private.identity_dispatch where status='pending' and invitation_id is not null for update").fetch_optional(&mut *db).await? else{return Ok(json!({"deliver":false}))};
    let invitation = d.try_get::<&str, _>("invitation_id")?;
    let org = d.try_get::<&str, _>("organisation_id")?;
    sqlx::query("select set_config('luminovia.identity_invite',$1,true)")
        .bind(invitation)
        .execute(&mut *db)
        .await?;
    let r=sqlx::query("select email,display_name,idempotency_key::text from private.identity_invitation where status='reserved' and requested_role='participant' and organisation_id=$1::text::uuid for update").bind(org).fetch_optional(&mut *db).await?;
    if sqlx::query(crate::worker_transitions::DISPATCH)
        .bind(if r.is_some() { "sending" } else { "failed" })
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(CONFLICT);
    }
    let Some(r) = r else {
        return Ok(json!({"deliver":false}));
    };
    Ok(
        json!({"deliver":true,"request_id":request,"invitation_id":invitation,"email":r.try_get::<&str,_>("email")?,
 "display_name":r.try_get::<&str,_>("display_name")?,"role":"participant","organisation_id":org,"idempotency_key":r.try_get::<&str,_>("idempotency_key")?}),
    )
}
pub async fn finish_company_participant_invitation(
    tx: &mut Tx<'_>,
    installation: &str,
    request: &str,
    success: bool,
) -> Result<()> {
    let db = &mut **tx;
    begin(db, installation, "dispatch", request).await?;
    if sqlx::query(crate::worker_transitions::DELIVERED)
        .bind(if success { "sent" } else { "failed" })
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(CONFLICT);
    }
    Ok(())
}
