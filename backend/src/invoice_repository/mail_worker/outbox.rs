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
        if !academy_mail_enabled(db).await? {
            return Ok(vec![]);
        }
    }
    if !(1..=100).contains(&limit) {
        return Err(BAD);
    }
    // Reclaim, requeue and lease against the same microsecond boundary.
    let reference = super::super::period::calendar_precision(jiff::Timestamp::now())?;
    let at = super::super::period::utc(reference);
    let expired = if push {
        "select id::text,state::text,attempts::int from private.relay_push where state in('leased','sending') and lease_until<=$1::text::timestamptz order by lease_until,id limit 100 for update skip locked"
    } else {
        "select id::text,state::text,attempts::int from private.relay_email where state in('leased','sending') and lease_until<=$1::text::timestamptz order by lease_until,id limit 100 for update skip locked"
    };
    let rows: Vec<(String, String, i32)> = sqlx::query_as(expired)
        .bind(&at)
        .fetch_all(&mut *db)
        .await?;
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
            "update private.relay_email set state='pending',attempts=v.n,lease_until=null,error_code='lease_expired',finished_at=null,available_at=$3::text::timestamptz from unnest($1::text[],$2::int[]) as v(k,n) where id=v.k::uuid"
        };
        let reset = sqlx::query(reset).bind(pending).bind(restored);
        let reset = if push { reset } else { reset.bind(&at) };
        reset.execute(&mut *db).await?;
    }
    if !uncertain.is_empty() {
        let stop = if push {
            crate::invoice_repository::delivery_activity::EXPIRED
        } else {
            crate::worker_transitions::EXPIRED
        };
        let mut write = sqlx::query(stop).bind(&uncertain).bind(&at);
        if push {
            let events = uncertain
                .iter()
                .map(|_| super::super::request_keys::fresh())
                .collect::<Result<Vec<_>>>()?;
            write = write.bind(events);
        }
        write.execute(&mut *db).await?;
    }
    let candidates = if push {
        "select id::text,attempts::int from private.relay_push where state='pending' and available_at<=$2::text::timestamptz and attempts<5 order by available_at,id limit $1 for update skip locked"
    } else {
        "select id::text,attempts::int from private.relay_email where state='pending' and available_at<=$2::text::timestamptz and attempts<5 order by available_at,id limit $1 for update skip locked"
    };
    let rows = sqlx::query_as::<_, (String, i32)>(candidates)
        .bind(limit)
        .bind(&at)
        .fetch_all(&mut *db)
        .await?;
    if rows.is_empty() {
        return Ok(vec![]);
    };
    let deadline = after(reference, 300)?;
    let (ids, attempts): (Vec<_>, Vec<_>) = rows.into_iter().map(|(id, a)| (id, a + 1)).unzip();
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
    let Some(delivery) = lock_delivery(db, push).await? else {
        return Ok(false);
    };
    // A replay of a confirmed completion is idempotent even after expiry.
    if delivery.last.as_deref() == Some(outcome) {
        return Ok(true);
    }
    let needs_authorization = !push && (!internal || delivery.release_bound);
    if !delivery.active("sending")
        || (outcome == "accepted" && needs_authorization && !delivery.authorized)
    {
        return Ok(false);
    }
    let attempts = delivery.attempts;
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
            delivery.now,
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
    let mut write = sqlx::query(update)
        .bind(state)
        .bind(delay)
        .bind(outcome)
        .bind(error)
        .bind((state != "pending").then(|| super::super::period::utc(delivery.now)));
    let action = match state {
        "pending" => None,
        "accepted" | "failed" | "suppressed" | "uncertain" => {
            let channel = if push { "push" } else { "mail" };
            Some(format!("{channel}.delivery_{state}"))
        }
        _ => return Err(INVALID),
    };
    if push {
        write = write.bind(
            action
                .as_ref()
                .map(|_| super::super::request_keys::fresh())
                .transpose()?,
        );
    }
    write = write.bind(action);
    let changed = write.execute(db).await?;
    if changed.rows_affected() != 1 {
        return Err(INVALID);
    }
    Ok(true)
}
