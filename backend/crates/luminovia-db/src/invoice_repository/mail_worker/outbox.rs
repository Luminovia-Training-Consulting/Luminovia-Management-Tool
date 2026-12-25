pub(super) mod dao;
mod signed_dao;
use super::*;
pub use signed_dao::disable_signature;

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
    let rows = dao::expired(db, push, &at).await?;
    // A crashed sender may have transmitted DATA. Never return an expired
    // sending lease to the queue. Leased-only rows retain their attempt count
    // so deterministic prepare failures dead-letter instead of looping forever.
    let ExpiredReclaim {
        pending,
        restored,
        uncertain,
        failed,
    } = classify_expired(rows);
    if !pending.is_empty() {
        dao::restore(db, push, pending, restored, &at).await?;
    }
    if !failed.is_empty() {
        let events = if push {
            Some(
                failed
                    .iter()
                    .map(|_| super::super::request_keys::fresh())
                    .collect::<Result<Vec<_>>>()?,
            )
        } else {
            None
        };
        transition_dao::fail_leased_expired(db, failed, &at, events).await?;
    }
    if !uncertain.is_empty() {
        let events = if push {
            Some(
                uncertain
                    .iter()
                    .map(|_| super::super::request_keys::fresh())
                    .collect::<Result<Vec<_>>>()?,
            )
        } else {
            None
        };
        transition_dao::expired(db, uncertain, &at, events).await?;
    }
    let rows = dao::candidates(db, push, limit, &at).await?;
    if rows.is_empty() {
        return Ok(vec![]);
    };
    let deadline = after(reference, 300)?;
    let (ids, attempts): (Vec<_>, Vec<_>) = rows.into_iter().map(|(id, a)| (id, a + 1)).unzip();
    let leases = (0..ids.len())
        .map(|_| super::super::request_keys::fresh())
        .collect::<Result<Vec<_>>>()?;
    let expected = ids.len();
    let rows = dao::claim(db, push, ids, attempts, deadline, leases).await?;
    if rows.len() != expected {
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
// An old lease must never turn off a renewed subscription, even on provider 410.
async fn deactivate_gone(db: &mut PgConnection) -> Result<()> {
    // The view joins the current delivery lease by both ID and generation.
    let Some((id, generation)) = dao::active_subscription(db).await? else {
        return Ok(());
    };
    let next = generation.checked_add(1).ok_or(INVALID)?;
    local_context!(&mut *db, "relay_advance" => next.to_string()).await?;
    let actual = signed_dao::disable(db, id, generation, next).await?;
    if actual != next {
        return Err(INVALID);
    }
    local_context!(db, "relay_advance" => "").await?;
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
    let action = match state {
        "pending" => None,
        "accepted" | "failed" | "suppressed" | "uncertain" => {
            let channel = if push { "push" } else { "mail" };
            Some(format!("{channel}.delivery_{state}"))
        }
        _ => return Err(INVALID),
    };
    let event = if push {
        action
            .as_ref()
            .map(|_| super::super::request_keys::fresh())
            .transpose()?
    } else {
        None
    };
    transition_dao::finish(
        db,
        push,
        transition_dao::Outcome {
            state,
            delay,
            outcome,
            error,
            at: (state != "pending").then(|| super::super::period::utc(delivery.now)),
            action,
            event,
        },
    )
    .await?;
    Ok(true)
}

#[derive(Default, PartialEq, Eq, Debug)]
struct ExpiredReclaim {
    pending: Vec<String>,
    restored: Vec<i32>,
    uncertain: Vec<String>,
    failed: Vec<String>,
}

fn classify_expired(rows: Vec<(String, String, i32)>) -> ExpiredReclaim {
    let mut out = ExpiredReclaim::default();
    for (key, state, attempts) in rows {
        if state == "sending" {
            out.uncertain.push(key);
        } else if attempts >= 5 {
            out.failed.push(key);
        } else {
            out.restored.push(attempts.max(0));
            out.pending.push(key);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_leased_rows_retain_attempts_and_dead_letter_at_five() {
        let got = classify_expired(vec![
            ("sending-row".into(), "sending".into(), 2),
            ("leased-1".into(), "leased".into(), 1),
            ("leased-4".into(), "leased".into(), 4),
            ("leased-5".into(), "leased".into(), 5),
            ("leased-0".into(), "leased".into(), -1),
        ]);
        assert_eq!(got.uncertain, ["sending-row"]);
        assert_eq!(got.pending, ["leased-1", "leased-4", "leased-0"]);
        assert_eq!(got.restored, [1, 4, 0]);
        assert_eq!(got.failed, ["leased-5"]);
    }
}
