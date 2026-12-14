use super::*;
use crate::invoice_repository::period as clock;

pub(super) async fn invited(
    db: &mut PgConnection,
    actor: &str,
    user: &str,
    org: &str,
    invitation: &str,
) -> Result<()> {
    let dispatch=sqlx::query("select class_id::text,delivery_class_bound,organisation_id::text from private.identity_dispatch order by id limit 2 for share").fetch_all(&mut *db).await?;
    let [d] = dispatch.as_slice() else {
        return Err(DENIED);
    };
    let class_id = d.try_get::<Option<&str>, _>("class_id")?;
    if d.try_get::<&str, _>("organisation_id")? != org
        || (d.try_get::<bool, _>("delivery_class_bound")? && class_id.is_none())
    {
        return Err(DENIED);
    }
    class(db, class_id).await?;
    let status: Option<String> =
        sqlx::query_scalar("select status from private.identity_membership for update")
            .fetch_optional(&mut *db)
            .await?;
    match status.as_deref() {
        Some("removed") => {
            sqlx::query("update private.identity_membership set status='pending',invitation_id=$1::text::uuid,link_request_id=null,invited_by=$2::text::uuid,class_id=$3::text::uuid,joined_at=null,removed_at=null,version=version+1").bind(invitation).bind(actor).bind(class_id).execute(db).await?;
        }
        None => {
            sqlx::query("insert into private.identity_membership(organisation_id,user_id,status,invitation_id,invited_by,class_id,version) values($1::text::uuid,$2::text::uuid,'pending',$3::text::uuid,$4::text::uuid,$5::text::uuid,1)").bind(org).bind(user).bind(invitation).bind(actor).bind(class_id).execute(db).await?;
        }
        _ => {}
    }
    Ok(())
}

pub(super) async fn managed(
    db: &mut PgConnection,
    actor: &str,
    user: &str,
    org: &str,
    class_id: Option<&str>,
) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('participant-membership:'||$1,0))")
        .bind(user)
        .execute(&mut *db)
        .await?;
    platform(db).await?;
    class(db, class_id).await?;
    let r = sqlx::query("select status,class_id::text from private.identity_membership for update")
        .fetch_optional(&mut *db)
        .await?;
    let at = clock::transaction_at(db).await?;
    let keep = if let Some(row) = &r {
        match row.try_get::<&str,_>("status")?{
 "active"=>true,
 "pending"=>sqlx::query("select 1 from private.identity_pending where (invitation_status='sent' and created_at>$1::text::timestamptz) or (link_status='pending' and expires_at>now())").bind(clock::deadline(at,-14*86400)?).fetch_optional(&mut *db).await?.is_some(),
 _=>false
 }
    } else {
        false
    };
    if keep {
        if r.as_ref()
            .ok_or(INVALID)?
            .try_get::<Option<&str>, _>("class_id")?
            == class_id
        {
            return Ok(());
        }
        sqlx::query(
            "update private.identity_membership set class_id=$1::text::uuid,version=version+1",
        )
        .bind(class_id)
        .execute(&mut *db)
        .await?;
    } else {
        let link:String=sqlx::query_scalar("insert into private.identity_link(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
 select $1::text::uuid,$2::text::uuid,gen_random_uuid(),luminovia_user_id,id,'pending',$4::text::timestamptz from private.identity_profile where id=$3::text::uuid and active returning id::text")
 .bind(org).bind(actor).bind(user).bind(clock::deadline(at,14*86400)?).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if r.is_some() {
            sqlx::query("update private.identity_membership set status='pending',invitation_id=null,link_request_id=$1::text::uuid,invited_by=$2::text::uuid,class_id=$3::text::uuid,joined_at=null,removed_at=null,version=version+1").bind(link).bind(actor).bind(class_id).execute(&mut *db).await?;
        } else {
            sqlx::query("insert into private.identity_membership(organisation_id,user_id,status,link_request_id,invited_by,class_id) values($1::text::uuid,$2::text::uuid,'pending',$3::text::uuid,$4::text::uuid,$5::text::uuid)").bind(org).bind(user).bind(link).bind(actor).bind(class_id).execute(&mut *db).await?;
        }
    }
    audit(
        db,
        actor,
        "company.participant_placement_saved",
        org,
        json!({"user_id":user,"class_id":class_id}),
    )
    .await
}

pub(super) async fn academy(
    db: &mut PgConnection,
    actor: &str,
    user: &str,
    org: &str,
    creation: &str,
) -> Result<()> {
    company(db).await?;
    let link:String=sqlx::query_scalar("insert into private.identity_link(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
 select $1::text::uuid,$2::text::uuid,$3::text::uuid,luminovia_user_id,id,'accepted',$5::text::timestamptz from private.identity_profile where id=$4::text::uuid and active returning id::text")
 .bind(org).bind(actor).bind(creation).bind(user).bind(clock::deadline(clock::transaction_at(db).await?,7*86400)?).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    sqlx::query("insert into private.identity_membership(organisation_id,user_id,status,link_request_id,invited_by,joined_at) values($1::text::uuid,$2::text::uuid,'active',$3::text::uuid,$4::text::uuid,now())").bind(org).bind(user).bind(link).bind(actor).execute(db).await?;
    Ok(())
}
