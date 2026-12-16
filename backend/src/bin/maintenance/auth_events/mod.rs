//! Project a bounded batch of GoTrue audit facts. No session, payload,
//! address or user credential ever enters this executable.
mod provision;
use super::{Connection, Duration, PgConnection, Result, SignedDuration, env, refused, timestamp};
use luminovia_backend::identifiers::UserId;
pub(crate) use provision::{emit, handoff};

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
use dao::{ACK, READ, WRITE};

pub(crate) async fn tick() -> std::result::Result<(), &'static str> {
    if env::var("LUMINOVIA_AUTH_EVENTS").as_deref() != Ok("auth-audit-v1") {
        return Err("auth event projection disabled");
    }
    let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
    installation
        .parse::<UserId>()
        .map_err(|_| "invalid installation")?;
    let options = crate::storage::options(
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
async fn run(options: &super::PgConnectOptions, installation: &str) -> Result<(usize, usize)> {
    let mut conn = PgConnection::connect_with(options).await?;
    let mut tx = conn.begin().await?;
    let db = &mut *tx;
    super::TransactionProfile::AuthEvents
        .prepare(db, LOGIN)
        .await?;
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
    for (id, tag, actor, occurred) in facts {
        seen.push(id);
        let Some((label, keep_actor)) = tag.as_deref().and_then(classify) else {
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
        actors.push(actor.filter(|value| keep_actor && value.parse::<UserId>().is_ok()));
        labels.push(label);
        dates.push(at.to_string());
    }
    dao::record(db, &actors, &labels, &dates).await?;
    dao::acknowledge(db, &seen).await?;
    dao::prune(db).await?;
    tx.commit().await?;
    Ok((seen.len(), labels.len()))
}
