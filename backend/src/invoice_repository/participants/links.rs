use super::{
    changes::{CONFLICT, company_lock, membership_lock},
    *,
};
use jiff::{SignedDuration, Timestamp};
const WINDOW: SignedDuration = SignedDuration::from_hours(14 * 24);
async fn now(db: &mut PgConnection) -> Result<Timestamp> {
    let s: String = sqlx::query_scalar("select transaction_timestamp()::text")
        .fetch_one(db)
        .await?;
    stamp(&s)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    p_organisation_id: String,
    p_luminovia_user_id: String,
    p_request_id: String,
}
pub(super) async fn link(db: &mut PgConnection, p: Link) -> Result<Value> {
    let org = uuid(&p.p_organisation_id)?;
    let req = uuid(&p.p_request_id)?;
    let raw = p.p_luminovia_user_id.trim_matches(' ');
    if !(1..=32).contains(&raw.chars().count()) || raw.contains('\0') {
        return Err(BAD);
    }
    let code = raw.to_uppercase();
    scope(db, &org, None).await?;
    company_lock(db).await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('participant-link:'||auth.uid()::text||':'||$1,0))")
        .bind(&org).execute(&mut *db).await?;
    let submitted = json!({"status":"request_submitted"});
    let prior:Option<(String,String)>=sqlx::query_as("select organisation_id::text,luminovia_user_id::text from private.participant_invite_prior where request_id=$1::text::uuid")
        .bind(&req).fetch_optional(&mut *db).await?;
    if let Some((company, previous)) = prior {
        if company != org || previous != code {
            return Err(CONFLICT);
        }
        return Ok(submitted);
    }
    let at = now(db).await?;
    let cutoff = at
        .checked_sub(SignedDuration::from_hours(1))
        .map_err(|_| INVALID)?;
    let recent=sqlx::query("select request_id from private.participant_invite_prior where created_at>$1::text::timestamptz limit 10")
        .bind(utc(cutoff)).fetch_all(&mut *db).await?;
    if recent.len() == 10 {
        return Ok(submitted);
    }
    // No target identity, membership state or rate-limit status leaves this transaction.
    sqlx::query("select set_config('luminovia.participant_code',$1,true)")
        .bind(&code)
        .execute(&mut *db)
        .await?;
    let candidate: Option<String> =
        sqlx::query_scalar("select id::text from private.participant_invite_candidate")
            .fetch_optional(&mut *db)
            .await?;
    let membership: Option<(String, i32)> = sqlx::query_as(
        "select status::text,version from private.participant_invite_membership for update",
    )
    .fetch_optional(&mut *db)
    .await?;
    let status = match (&candidate, &membership) {
        (None, _) => "unmatched",
        (_, Some((s, _))) if s == "active" => "already_member",
        _ => "pending",
    };
    let expires = at.checked_add(WINDOW).map_err(|_| INVALID)?;
    let target = candidate.filter(|_| status == "pending");
    let id:String=sqlx::query_scalar("insert into private.participant_invite_link(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        values($1::text::uuid,auth.uid(),$2::text::uuid,$3,$4::text::uuid,$5,$6::text::timestamptz) returning id::text")
        .bind(&org).bind(req).bind(code).bind(&target).bind(status).bind(utc(expires)).fetch_one(&mut *db).await?;
    if let Some(user) = target {
        match membership {
            None => {
                sqlx::query("insert into private.participant_invite_membership(organisation_id,user_id,status,link_request_id,invited_by,version)
                values($1::text::uuid,$2::text::uuid,'pending',$3::text::uuid,auth.uid(),1)")
                .bind(org).bind(user).bind(id).execute(db).await?;
            }
            Some((state, version)) if state == "removed" => {
                let next = version.checked_add(1).ok_or(CONFLICT)?;
                let changed=sqlx::query("update private.participant_invite_membership set status='pending',invitation_id=null,link_request_id=$1::text::uuid,
                    invited_by=auth.uid(),joined_at=null,removed_at=null,version=$2 where status='removed' and version=$3")
                    .bind(id).bind(next).bind(version).execute(db).await?;
                if changed.rows_affected() != 1 {
                    return Err(CONFLICT);
                }
            }
            _ => {}
        }
    }
    Ok(submitted)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Accept {
    p_organisation_id: String,
    p_request_id: String,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Remove {
    p_organisation_id: String,
    p_user_id: String,
    p_request_id: String,
    p_expected_version: i32,
}

pub(super) async fn accept(db: &mut PgConnection, p: Accept) -> Result<Value> {
    let user: String = sqlx::query_scalar("select id::text from private.participant_learner")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    change(db, p, user, true).await
}
pub(super) async fn remove(db: &mut PgConnection, p: Remove) -> Result<Value> {
    change(
        db,
        Accept {
            p_organisation_id: p.p_organisation_id,
            p_request_id: p.p_request_id,
            p_expected_version: p.p_expected_version,
        },
        uuid(&p.p_user_id)?,
        false,
    )
    .await
}
async fn change(db: &mut PgConnection, p: Accept, user: String, accepting: bool) -> Result<Value> {
    let command = if accepting { "accept" } else { "remove" };
    let org = uuid(&p.p_organisation_id)?;
    let req = uuid(&p.p_request_id)?;
    scope(db, &org, Some(&user)).await?;
    changes::require(db, "select id from private.participant_writer").await?;
    membership_lock(db, &user).await?;
    sqlx::query("select set_config('luminovia.participant_request',$1,true)")
        .bind(&req)
        .execute(&mut *db)
        .await?;
    let prior:Option<(String,String,String,String)>=sqlx::query_as("select organisation_id::text,user_id::text,command,result::text from private.participant_change_receipt")
        .fetch_optional(&mut *db).await?;
    if let Some((company, person, action, result)) = prior {
        if company != org || person != user || action != command {
            return Err(BAD);
        }
        return serde_json::from_str(&result).map_err(|_| INVALID);
    }
    company_lock(db).await?;
    let row=sqlx::query("select status,version,invitation_id::text,link_request_id::text from private.participant_change_membership for update")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let status = row.try_get::<&str, _>("status")?;
    if accepting && status != "pending" {
        return Err(DENIED);
    }
    let mut version: i32 = row.try_get("version")?;
    if p.p_expected_version != version {
        return Err(CONFLICT);
    }
    if accepting || status != "removed" {
        let next = version.checked_add(1).ok_or(CONFLICT)?;
        if accepting {
            let email = row.try_get::<Option<&str>, _>("invitation_id")?.is_some();
            let link = row.try_get::<Option<&str>, _>("link_request_id")?.is_some();
            verify(db, email, link).await?;
            let changed=sqlx::query("update private.participant_change_membership set status='active',joined_at=clock_timestamp(),removed_at=null,version=$1 where version=$2")
                .bind(next).bind(version).execute(&mut *db).await?;
            if changed.rows_affected() != 1 {
                return Err(CONFLICT);
            }
            if link {
                let changed=sqlx::query("update private.participant_change_link set status='accepted' where status='pending'").execute(&mut *db).await?;
                if changed.rows_affected() != 1 {
                    return Err(CONFLICT);
                }
            }
        } else {
            let changed=sqlx::query("update private.participant_change_membership set status='removed',removed_at=clock_timestamp(),version=$1 where version=$2")
                .bind(next).bind(version).execute(&mut *db).await?;
            if changed.rows_affected() != 1 {
                return Err(CONFLICT);
            }
            sqlx::query("update private.participant_change_enrolments set status='removed',updated_at=clock_timestamp() where status='enrolled'").execute(&mut *db).await?;
        }
        version = next;
    }
    let (result, event) = if accepting {
        (
            json!({"status":"accepted","organisation_id":org,"version":version}),
            "company.participant_link_accepted",
        )
    } else {
        (
            json!({"status":"removed","organisation_id":org,"user_id":user,"version":version}),
            "company.participant_membership_removed",
        )
    };
    sqlx::query("insert into private.participant_change_receipt(actor_id,request_id,organisation_id,user_id,command,result)
        values(auth.uid(),$1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5::text::jsonb)")
        .bind(req).bind(&org).bind(&user).bind(command).bind(result.to_string()).execute(&mut *db).await?;
    sqlx::query(
        "insert into private.participant_change_audit(actor_id,action,resource_id,details)
        values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    )
    .bind(event)
    .bind(org)
    .bind(json!({"user_id":user,"version":version}).to_string())
    .execute(db)
    .await?;
    Ok(result)
}
async fn verify(db: &mut PgConnection, email: bool, link: bool) -> Result<()> {
    let at = now(db).await?;
    if email {
        let sent: String =
            sqlx::query_scalar("select created_at::text from private.participant_change_email")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        if stamp(&sent)? <= at.checked_sub(WINDOW).map_err(|_| INVALID)? {
            return Err(DENIED);
        }
    }
    if link {
        let expires:String=sqlx::query_scalar("select expires_at::text from private.participant_change_link where status='pending' for update")
            .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if stamp(&expires)? <= at {
            return Err(DENIED);
        }
    }
    Ok(())
}
