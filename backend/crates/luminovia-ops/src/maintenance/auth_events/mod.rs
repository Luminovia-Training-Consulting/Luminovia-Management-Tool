//! Project a bounded batch of GoTrue audit facts. No session, payload,
//! address or user credential ever enters this executable.
mod provision;
mod provision_dao;
use super::{Connection, Duration, PgConnection, Result, SignedDuration, env, refused, timestamp};
use luminovia_domain::identifiers::UserId;
pub(crate) use provision::{emit, handoff, refresh};

const LOGIN: &str = "luminovia_auth_events";
// Keep the private projection allowlists and the worker's tag dispatch
// generated from one list, including which events may retain an actor.
macro_rules! auth_events {
    ($(($source:literal, $action:literal, $actor:literal $(,)?)),+ $(,)?) => {
        const EVENTS: &[(&str, &str, bool)] = &[$(($source, $action, $actor)),+];
        fn classify(tag: &str) -> Option<(&'static str, bool)> {
            match tag {
                $($source => Some(($action, $actor)),)+
                _ => None,
            }
        }
    };
}
auth_events![
    ("user_signedup", "account.auth.created", true),
    ("user_invited", "account.auth.invited", true),
    ("user_modified", "account.auth.updated", true),
    (
        "user_updated_password",
        "account.auth.password_updated",
        true,
    ),
    ("user_deleted", "account.auth.deleted", true),
    (
        "user_recovery_requested",
        "mail.auth.recovery_requested",
        false,
    ),
    (
        "user_confirmation_requested",
        "mail.auth.confirmation_requested",
        false,
    ),
    (
        "user_email_change_requested",
        "mail.auth.email_change_requested",
        false,
    ),
];

mod dao;

pub(crate) async fn tick() -> std::result::Result<(), &'static str> {
    if env::var("LUMINOVIA_AUTH_EVENTS").as_deref() != Ok("auth-audit-v1") {
        return Err("auth event projection disabled");
    }
    let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
    installation
        .parse::<UserId>()
        .map_err(|_| "invalid installation")?;
    let options = luminovia_db::storage::options(
        [
            env::var_os("LUMINOVIA_INVOICE_DB_SOCKET"),
            env::var_os("LUMINOVIA_INVOICE_DB_DATABASE"),
            Some(LOGIN.into()),
            env::var_os("LUMINOVIA_AUTH_EVENTS_DB_PASSWORD_FILE"),
        ],
        "invalid auth event database settings",
    )?;
    match tokio::time::timeout(Duration::from_secs(40), run(&options, &installation)).await {
        Ok(Ok((read, written))) => {
            println!("auth-events consumed {read} published {written}");
            Ok(())
        }
        _ => Err("auth event projection unavailable"),
    }
}
const AUTH_REVOKE_CHANNEL: &str = "luminovia_auth_revoke";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RevocationKind {
    Invalidate,
    Delete,
}

fn revocation_kind(tag: &str) -> Option<RevocationKind> {
    match tag {
        "user_deleted" => Some(RevocationKind::Delete),
        "user_updated_password" | "user_modified" => Some(RevocationKind::Invalidate),
        _ => None,
    }
}

fn record_revocation(
    revocations: &mut std::collections::BTreeMap<String, RevocationKind>,
    tag: &str,
    actor: &str,
) {
    let Some(kind) = revocation_kind(tag) else {
        return;
    };
    let Ok(canonical) = actor.parse::<UserId>().map(|id| id.to_string()) else {
        return;
    };
    revocations
        .entry(canonical)
        .and_modify(|existing| {
            if kind == RevocationKind::Delete {
                *existing = RevocationKind::Delete;
            }
        })
        .or_insert(kind);
}

fn revocation_payload(user_id: &str, kind: RevocationKind) -> String {
    match kind {
        RevocationKind::Delete => format!("delete:{user_id}"),
        RevocationKind::Invalidate => format!("invalidate:{user_id}"),
    }
}

async fn run(options: &super::PgConnectOptions, installation: &str) -> Result<(usize, usize)> {
    let mut conn = PgConnection::connect_with(options).await?;
    let mut tx = super::TransactionProfile::AuthEvents
        .start(&mut conn, LOGIN)
        .await?;
    let db = &mut *tx;
    let raw = dao::begin(db, installation).await?;
    let now = timestamp(&raw)?;
    let cutoff = now
        .checked_sub(SignedDuration::from_hours(720))
        .map_err(|_| refused())?;
    let facts = dao::pending(db).await?;
    let mut seen = Vec::with_capacity(facts.len());
    let mut actors = Vec::with_capacity(facts.len());
    let mut labels = Vec::with_capacity(facts.len());
    let mut dates = Vec::with_capacity(facts.len());
    let mut revocations = std::collections::BTreeMap::new();
    for (id, tag, actor, occurred) in facts {
        seen.push(id);
        let Some(tag_ref) = tag.as_deref() else {
            continue;
        };
        let Some((label, keep_actor)) = classify(tag_ref) else {
            continue;
        };
        let at = match occurred.as_deref() {
            Some("-infinity") => continue,
            None | Some("infinity") => now,
            Some(value) => timestamp(value)?.min(now),
        };
        if at <= cutoff {
            continue;
        }
        let valid_actor = actor.filter(|value| keep_actor && value.parse::<UserId>().is_ok());
        if let Some(ref uid) = valid_actor {
            record_revocation(&mut revocations, tag_ref, uid);
        }
        actors.push(valid_actor);
        labels.push(label);
        dates.push(at.to_string());
    }
    dao::record(db, &actors, &labels, &dates).await?;
    dao::acknowledge(db, &seen).await?;
    dao::prune(db).await?;
    for (uid, kind) in revocations {
        let payload = revocation_payload(&uid, kind);
        luminovia_db::storage::emit_pg_notify(db, AUTH_REVOKE_CHANNEL, &payload).await?;
    }
    tx.commit().await?;
    Ok((seen.len(), labels.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn maps_only_account_mutation_events_and_prefers_delete() {
        let uid = "00000000-0000-4000-8000-000000000042";
        let upper = uid.to_ascii_uppercase();
        let other = "00000000-0000-4000-8000-000000000099";
        let mut revocations = BTreeMap::new();

        for ignored in [
            "user_signedup",
            "user_invited",
            "user_recovery_requested",
            "user_confirmation_requested",
            "user_email_change_requested",
            "unknown",
        ] {
            record_revocation(&mut revocations, ignored, uid);
        }
        assert!(revocations.is_empty());

        record_revocation(&mut revocations, "user_modified", &upper);
        assert_eq!(revocations.get(uid), Some(&RevocationKind::Invalidate));
        assert_eq!(
            revocation_payload(uid, revocations[uid]),
            format!("invalidate:{uid}")
        );

        record_revocation(&mut revocations, "user_updated_password", other);
        assert_eq!(revocations.get(other), Some(&RevocationKind::Invalidate));

        record_revocation(&mut revocations, "user_deleted", uid);
        record_revocation(&mut revocations, "user_modified", uid);
        assert_eq!(revocations.get(uid), Some(&RevocationKind::Delete));
        assert_eq!(
            revocation_payload(uid, revocations[uid]),
            format!("delete:{uid}")
        );

        record_revocation(&mut revocations, "user_deleted", "not-a-uuid");
        assert_eq!(revocations.len(), 2);
    }
}
