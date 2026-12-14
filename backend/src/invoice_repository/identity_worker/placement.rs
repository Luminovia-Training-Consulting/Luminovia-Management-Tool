use super::*;
use crate::invoice_repository::{period as clock, request_keys};

enum Origin<'a> {
    Invitation(&'a str),
    Link(&'a str),
}

// The worker view binds the organisation and user to a single reservation.
// Preserve the locked version even for no-op and pending-link decisions.
struct Membership {
    status: String,
    class_id: Option<String>,
    version: i32,
}

impl Membership {
    async fn lock(db: &mut PgConnection) -> Result<Option<Self>> {
        let current = sqlx::query_as::<_, (String, Option<String>, i32)>(
            "select status,class_id::text,version from private.identity_membership for update",
        )
        .fetch_optional(db)
        .await?;
        Ok(current.map(|(status, class_id, version)| Self {
            status,
            class_id,
            version,
        }))
    }

    async fn change_class(&self, db: &mut PgConnection, class_id: Option<&str>) -> Result<()> {
        let next = self.version.checked_add(1).ok_or(CONFLICT)?;
        let stored = sqlx::query_scalar::<_, i32>(
            "update private.identity_membership set class_id=$1::text::uuid,version=$2
             where version=$3 returning version",
        )
        .bind(class_id)
        .bind(next)
        .bind(self.version)
        .fetch_optional(db)
        .await?;
        if stored != Some(next) {
            return Err(CONFLICT);
        }
        Ok(())
    }
}

async fn pending(
    db: &mut PgConnection,
    previous: Option<&Membership>,
    actor: &str,
    user: &str,
    org: &str,
    class_id: Option<&str>,
    origin: Origin<'_>,
) -> Result<()> {
    let (invite, link) = match origin {
        Origin::Invitation(id) => (Some(id), None),
        Origin::Link(id) => (None, Some(id)),
    };
    let (next, stored) = if let Some(row) = previous {
        let next = row.version.checked_add(1).ok_or(CONFLICT)?;
        let stored = sqlx::query_scalar::<_, i32>(
            "update private.identity_membership set status='pending',invitation_id=$1::text::uuid,
             link_request_id=$2::text::uuid,invited_by=$3::text::uuid,class_id=$4::text::uuid,
             joined_at=null,removed_at=null,version=$5 where version=$6 returning version",
        )
        .bind(invite)
        .bind(link)
        .bind(actor)
        .bind(class_id)
        .bind(next)
        .bind(row.version)
        .fetch_optional(db)
        .await?;
        (next, stored)
    } else {
        let stored=sqlx::query_scalar::<_,i32>(
           "insert into private.identity_membership(organisation_id,user_id,status,invitation_id,link_request_id,invited_by,class_id,version)
            values($1::text::uuid,$2::text::uuid,'pending',$3::text::uuid,$4::text::uuid,$5::text::uuid,$6::text::uuid,1)
            returning version"
        ).bind(org).bind(user).bind(invite).bind(link).bind(actor).bind(class_id)
        .fetch_optional(db).await?;
        (1, stored)
    };
    if stored != Some(next) {
        return Err(CONFLICT);
    }
    Ok(())
}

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
    let current = Membership::lock(db).await?;
    if current.as_ref().is_none_or(|m| m.status == "removed") {
        pending(
            db,
            current.as_ref(),
            actor,
            user,
            org,
            class_id,
            Origin::Invitation(invitation),
        )
        .await?;
    }
    Ok(())
}

const INVITATION_WINDOW: i64 = 14 * 86_400;

fn after(value: Option<&str>, cutoff: jiff::Timestamp) -> Result<bool> {
    match value {
        None | Some("-infinity") => Ok(false),
        Some("infinity") => Ok(true),
        Some(value) => Ok(clock::stamp(value)? > cutoff),
    }
}

// The membership is already locked. Its primary key and the two optional
// foreign keys select at most one pair of invitation and link facts.
async fn keep_pending(db: &mut PgConnection, at: jiff::Timestamp) -> Result<bool> {
    let Some(row) = sqlx::query(
        "select invitation_status,created_at::text,link_status,expires_at::text
        from private.identity_pending",
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(false);
    };
    let sent = row.try_get::<Option<&str>, _>("invitation_status")? == Some("sent");
    let linked = row.try_get::<Option<&str>, _>("link_status")? == Some("pending");
    Ok((sent
        && after(
            row.try_get("created_at")?,
            clock::shift(at, -INVITATION_WINDOW)?,
        )?)
        || (linked && after(row.try_get("expires_at")?, at)?))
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
    let current = Membership::lock(db).await?;
    let at = clock::transaction_at(db).await?;
    let keep = match current.as_ref().map(|m| m.status.as_str()) {
        Some("active") => true,
        Some("pending") => keep_pending(db, at).await?,
        _ => false,
    };
    if keep {
        let member = current.as_ref().ok_or(INVALID)?;
        if member.class_id.as_deref() == class_id {
            return Ok(());
        }
        member.change_class(db, class_id).await?;
    } else {
        let link:String=sqlx::query_scalar(
          "insert into private.identity_link(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
           select $1::text::uuid,$2::text::uuid,$5::text::uuid,luminovia_user_id,id,'pending',$4::text::timestamptz
           from private.identity_profile where id=$3::text::uuid and active returning id::text")
           .bind(org).bind(actor).bind(user).bind(clock::deadline(at, INVITATION_WINDOW)?)
           .bind(request_keys::fresh()?).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        pending(
            db,
            current.as_ref(),
            actor,
            user,
            org,
            class_id,
            Origin::Link(&link),
        )
        .await?;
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
    let joined = clock::transaction_at(db).await?;
    let link:String=sqlx::query_scalar("insert into private.identity_link(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
 select $1::text::uuid,$2::text::uuid,$3::text::uuid,luminovia_user_id,id,'accepted',$5::text::timestamptz from private.identity_profile where id=$4::text::uuid and active returning id::text")
 .bind(org).bind(actor).bind(creation).bind(user).bind(clock::deadline(joined,7*86400)?).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    sqlx::query("insert into private.identity_membership(organisation_id,user_id,status,link_request_id,invited_by,joined_at) values($1::text::uuid,$2::text::uuid,'active',$3::text::uuid,$4::text::uuid,$5::text::timestamptz)").bind(org).bind(user).bind(link).bind(actor).bind(clock::utc(joined)).execute(db).await?;
    Ok(())
}
