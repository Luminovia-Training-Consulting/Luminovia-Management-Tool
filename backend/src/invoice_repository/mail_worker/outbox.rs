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
        "select id::text,state::text,attempts::int from private.relay_push where state in('leased','sending') and lease_until<=now() order by lease_until,id limit 100 for update skip locked"
    } else {
        "select id::text,state::text,attempts::int from private.relay_email where state in('leased','sending') and lease_until<=now() order by lease_until,id limit 100 for update skip locked"
    };
    let rows: Vec<(String, String, i32)> = sqlx::query_as(expired).fetch_all(&mut *db).await?;
    // A crashed sender may have transmitted DATA. Never return an expired
    // sending lease to the queue. A leased-only attempt did not touch the wire.
    let mut pending = Vec::new();
    let mut restored = Vec::new();
    let mut uncertain = Vec::new();
    for (key, state, attempts) in rows {
        if state == "sending" {
            uncertain.push(key)
        } else {
            restored.push(attempts.saturating_sub(1).max(0));
            pending.push(key)
        }
    }
    if !pending.is_empty() {
        let reset = if push {
            "update private.relay_push set state='pending',attempts=v.n,lease_until=null,error_code='lease_expired',finished_at=null from unnest($1::text[],$2::int[]) as v(k,n) where id=v.k::uuid"
        } else {
            "update private.relay_email set state='pending',attempts=v.n,lease_until=null,error_code='lease_expired',finished_at=null,available_at=now() from unnest($1::text[],$2::int[]) as v(k,n) where id=v.k::uuid"
        };
        sqlx::query(reset)
            .bind(pending)
            .bind(restored)
            .execute(&mut *db)
            .await?;
    }
    if !uncertain.is_empty() {
        let stop = if push {
            crate::invoice_repository::delivery_activity::EXPIRED
        } else {
            crate::worker_transitions::EXPIRED
        };
        sqlx::query(stop).bind(uncertain).execute(&mut *db).await?;
    }
    let candidates = if push {
        "select id::text,attempts::int,now()::text from private.relay_push where state='pending' and available_at<=now() and attempts<5 order by available_at,id limit $1 for update skip locked"
    } else {
        "select id::text,attempts::int,now()::text from private.relay_email where state='pending' and available_at<=now() and attempts<5 order by available_at,id limit $1 for update skip locked"
    };
    let rows = sqlx::query_as::<_, (String, i32, String)>(candidates)
        .bind(limit)
        .fetch_all(&mut *db)
        .await?;
    let Some((_, _, reference)) = rows.first() else {
        return Ok(vec![]);
    };
    let deadline = after(super::super::period::stamp(reference)?, 300)?;
    let (ids, attempts): (Vec<_>, Vec<_>) = rows.into_iter().map(|(id, a, _)| (id, a + 1)).unzip();
    let leases = (0..ids.len())
        .map(|_| super::super::request_keys::fresh())
        .collect::<Result<Vec<_>>>()?;
    let claim = if push {
        "update private.relay_push set state='leased',attempts=v.n,lease_token=v.token::uuid,lease_until=$3::text::timestamptz,last_outcome=null
         from unnest($1::text[],$2::int[],$4::text[]) as v(k,n,token) where id=v.k::uuid and state='pending' returning id::text,lease_token::text"
    } else {
        "update private.relay_email set state='leased',attempts=v.n,lease_token=v.token::uuid,lease_until=$3::text::timestamptz,last_outcome=null,academy_authorized_at=null
         from unnest($1::text[],$2::int[],$4::text[]) as v(k,n,token) where id=v.k::uuid and state='pending' returning id::text,lease_token::text"
    };
    let rows: Vec<(String, String)> = sqlx::query_as(claim)
        .bind(&ids)
        .bind(attempts)
        .bind(deadline)
        .bind(leases)
        .fetch_all(db)
        .await?;
    if rows.len() != ids.len() {
        return Err(INVALID);
    }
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
// The installer binds the consent hook to this exact statement. An old
// lease must never turn off a renewed subscription, even on provider 410.
pub const DISABLE_GONE: &str = "update private.relay_subscriptions
 set active=false,updated_at=now(),consent_generation=$3
 where id=$1::text::uuid and active and consent_generation=$2 returning consent_generation";

async fn deactivate_gone(db: &mut PgConnection) -> Result<()> {
    // The view joins the current delivery lease by both ID and generation.
    let Some((id,generation))=sqlx::query_as::<_,(String,i64)>(
        "select id::text,consent_generation from private.relay_subscriptions where active for update")
        .fetch_optional(&mut *db).await? else { return Ok(()); };
    let next = generation.checked_add(1).ok_or(INVALID)?;
    sqlx::query("select set_config('luminovia.relay_advance',$1,true)")
        .bind(next.to_string())
        .execute(&mut *db)
        .await?;
    let actual = sqlx::query_scalar::<_, i64>(DISABLE_GONE)
        .bind(id)
        .bind(generation)
        .bind(next)
        .fetch_one(&mut *db)
        .await?;
    if actual != next {
        return Err(INVALID);
    }
    sqlx::query("select set_config('luminovia.relay_advance','',true)")
        .execute(db)
        .await?;
    Ok(())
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
        "select now()::text,last_outcome::text,state='sending' and lease_until>now(),attempts::int,true from private.relay_push for update"
    } else {
        "select now()::text,last_outcome::text,state='sending' and lease_until>now(),attempts::int,academy_release_commit is null or academy_authorized_at is not null from private.relay_email for update"
    };
    let Some((clock, last, sending, attempts, authorized)) =
        sqlx::query_as::<_, (String, Option<String>, Option<bool>, i32, bool)>(select)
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
            deactivate_gone(db).await?;
            "suppressed"
        }
        "retry" if attempts < 5 => "pending",
        "retry" => "failed",
        other => other,
    };
    let delay = if outcome == "retry" {
        let base = (30_i32 << attempts.clamp(0, 7)).min(3600);
        Some(after(
            super::super::period::stamp(&clock)?,
            base.max(retry_after.unwrap_or_default()),
        )?)
    } else {
        None
    };
    let update = if push {
        crate::invoice_repository::delivery_activity::FINISHED
    } else {
        crate::worker_transitions::FINISHED
    };
    let changed = sqlx::query(update)
        .bind(state)
        .bind(delay)
        .bind(outcome)
        .bind(error)
        .bind((state != "pending").then_some(clock))
        .execute(db)
        .await?;
    if changed.rows_affected() != 1 {
        return Err(INVALID);
    }
    Ok(true)
}
