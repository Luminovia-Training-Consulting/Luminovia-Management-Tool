use super::*;

pub struct Lease {
    pub id: String,
    pub lease_token: String,
}

pub async fn lease_notification_emails(
    tx: &mut Tx<'_>,
    installation: &str,
    limit: i32,
) -> Result<Vec<Lease>> {
    lease(tx, installation, limit, false).await
}
pub async fn lease_notification_push(
    tx: &mut Tx<'_>,
    installation: &str,
    limit: i32,
) -> Result<Vec<Lease>> {
    lease(tx, installation, limit, true).await
}
async fn lease(
    db: &mut PgConnection,
    installation: &str,
    limit: i32,
    push: bool,
) -> Result<Vec<Lease>> {
    let internal = scope(
        db,
        installation,
        if push { "lease_push" } else { "lease_email" },
        None,
        None,
    )
    .await?;
    if !internal {
        if push {
            return Err(DENIED);
        }
        if sqlx::query("select release_commit from private.relay_scope cross join private.relay_config where licence='active' and release_commit is not null and smtp_enabled and configured").fetch_optional(&mut *db).await?.is_none(){return Ok(vec![])}
    }
    if !(1..=100).contains(&limit) {
        return Err(BAD);
    }
    let expired = if push {
        "select id::text,state::text from private.relay_push where state in('leased','sending') and lease_until<=now() order by lease_until,id limit 100 for update skip locked"
    } else {
        "select id::text,state::text from private.relay_email where state in('leased','sending') and lease_until<=now() order by lease_until,id limit 100 for update skip locked"
    };
    let rows: Vec<(String, String)> = sqlx::query_as(expired).fetch_all(&mut *db).await?;
    // A crashed sender may have transmitted DATA. Never return an expired
    // sending lease to the queue. A leased-only attempt did not touch the wire.
    let mut pending = Vec::new();
    let mut uncertain = Vec::new();
    for (key, state) in rows {
        if state == "sending" {
            uncertain.push(key)
        } else {
            pending.push(key)
        }
    }
    if !pending.is_empty() {
        let reset = if push {
            "update private.relay_push set state='pending',attempts=greatest(0,attempts-1),lease_until=null,error_code='lease_expired',finished_at=null where id=any($1::text[]::uuid[])"
        } else {
            "update private.relay_email set state='pending',attempts=greatest(0,attempts-1),lease_until=null,error_code='lease_expired',finished_at=null,available_at=now() where id=any($1::text[]::uuid[])"
        };
        sqlx::query(reset).bind(pending).execute(&mut *db).await?;
    }
    if !uncertain.is_empty() {
        let stop = if push {
            "update private.relay_push set state='uncertain',lease_until=null,error_code='lease_expired',finished_at=now() where id=any($1::text[]::uuid[])"
        } else {
            "update private.relay_email set state='uncertain',lease_until=null,error_code='send_lease_expired',finished_at=now(),available_at=now() where id=any($1::text[]::uuid[])"
        };
        sqlx::query(stop).bind(uncertain).execute(&mut *db).await?;
    }
    let claim = if push {
        "with candidate as (select id from private.relay_push where state='pending' and available_at<=now() and attempts<5 order by available_at,id limit $1 for update skip locked)
 update private.relay_push set state='leased',attempts=attempts+1,lease_token=gen_random_uuid(),lease_until=now()+interval '5 minutes',last_outcome=null
 where id in(select id from candidate) returning id::text,lease_token::text"
    } else {
        "with candidate as (select id from private.relay_email where state='pending' and available_at<=now() and attempts<5 order by available_at,id limit $1 for update skip locked)
 update private.relay_email set state='leased',attempts=attempts+1,lease_token=gen_random_uuid(),lease_until=now()+interval '5 minutes',last_outcome=null,academy_authorized_at=null
 where id in(select id from candidate) returning id::text,lease_token::text"
    };
    let rows: Vec<(String, String)> = sqlx::query_as(claim).bind(limit).fetch_all(db).await?;
    Ok(rows
        .into_iter()
        .map(|(id, lease_token)| Lease { id, lease_token })
        .collect())
}

pub async fn finish_notification_email(
    tx: &mut Tx<'_>,
    installation: &str,
    id: &str,
    token: &str,
    outcome: &str,
    error: Option<&str>,
) -> Result<bool> {
    let internal = scope(tx, installation, "finish_email", Some(id), Some(token)).await?;
    finish(tx, outcome, error, None, false, internal).await
}
pub async fn finish_notification_push(
    tx: &mut Tx<'_>,
    installation: &str,
    id: &str,
    token: &str,
    outcome: &str,
    error: Option<&str>,
    retry_after: Option<i32>,
) -> Result<bool> {
    if !scope(tx, installation, "finish_push", Some(id), Some(token)).await? {
        return Err(DENIED);
    }
    finish(tx, outcome, error, retry_after, true, true).await
}
async fn finish(
    db: &mut PgConnection,
    outcome: &str,
    error: Option<&str>,
    retry_after: Option<i32>,
    push: bool,
    internal: bool,
) -> Result<bool> {
    if !(matches!(outcome, "accepted" | "retry" | "failed" | "uncertain")
        || push && outcome == "gone")
        || error.is_some_and(|s| {
            !(1..=64).contains(&s.len())
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
        || retry_after.is_some_and(|s| !(0..=86400).contains(&s))
    {
        return Err(BAD);
    }
    let select = if push {
        "select last_outcome::text,state='sending' and lease_until>now(),attempts::int,true from private.relay_push for update"
    } else {
        "select last_outcome::text,state='sending' and lease_until>now(),attempts::int,academy_release_commit is null or academy_authorized_at is not null from private.relay_email for update"
    };
    let Some((last, sending, attempts, authorized)) =
        sqlx::query_as::<_, (Option<String>, Option<bool>, i32, bool)>(select)
            .fetch_optional(&mut *db)
            .await?
    else {
        return Ok(false);
    };
    if last.as_deref() == Some(outcome) {
        return Ok(true);
    }
    if sending != Some(true) || (!push && outcome == "accepted" && !authorized) {
        return Ok(false);
    }
    if !internal
        && outcome == "accepted"
        && sqlx::query("select id from private.relay_email where academy_authorized_at is not null")
            .fetch_optional(&mut *db)
            .await?
            .is_none()
    {
        return Ok(false);
    }
    let state = match outcome {
        "gone" => {
            sqlx::query(
                "update private.relay_subscriptions set active=false,updated_at=now() where active",
            )
            .execute(&mut *db)
            .await?;
            "suppressed"
        }
        "retry" if attempts < 5 => "pending",
        "retry" => "failed",
        other => other,
    };
    let delay = if outcome == "retry" {
        let base = (30_i32 << attempts.clamp(0, 7)).min(3600);
        Some(base.max(retry_after.unwrap_or_default()))
    } else {
        None
    };
    let update = if push {
        "update private.relay_push set state=$1,available_at=coalesce(now()+$2::int*interval '1 second',available_at),lease_until=null,last_outcome=$3,error_code=$4,finished_at=case when $5 then null else now() end"
    } else {
        "update private.relay_email set state=$1,available_at=coalesce(now()+$2::int*interval '1 second',available_at),lease_until=null,last_outcome=$3,error_code=$4,finished_at=case when $5 then null else now() end"
    };
    let changed = sqlx::query(update)
        .bind(state)
        .bind(delay)
        .bind(outcome)
        .bind(error)
        .bind(state == "pending")
        .execute(db)
        .await?;
    if changed.rows_affected() != 1 {
        return Err(INVALID);
    }
    Ok(true)
}
