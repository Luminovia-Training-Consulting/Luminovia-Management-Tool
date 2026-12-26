pub(crate) mod academy;
pub(crate) mod activation;
pub(crate) mod alerts;
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod atomic_recovery;
pub(crate) mod auth_events;
pub(crate) mod baseline;
mod chat;
#[cfg(target_os = "linux")]
pub(crate) mod checkpoint;
#[cfg(target_os = "linux")]
pub(crate) mod complete_backup;
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod daily_updates;
mod dao;
pub(crate) mod database_dao;
#[cfg(target_os = "linux")]
pub(crate) mod database_socket;
pub(crate) mod dba_indexes_dao;
pub(crate) mod log_partitioning_dao;
pub(crate) mod probe_queries;
use luminovia_domain::{edge_inputs, native_inputs};
#[cfg(target_os = "linux")]
pub(crate) mod update_backup;
use dao::Batch;
pub(crate) mod edge_groups {
    //! Only remove adapters whose ingress and worker handoff is already approved.
    //! The installed controller independently pins each sorted path group.
    use super::edge_inputs::GROUPS;
    use super::native_inputs::DELIVERY_GROUPS as DELIVERY;
    use std::{
        collections::{BTreeMap, BTreeSet},
        io::{self, Read},
    };

    const INVALID: &str = "invalid_edge_handoff";

    pub(crate) fn run() -> Result<(), &'static str> {
        let mut bytes = Vec::new();
        io::stdin()
            .lock()
            .take(4097)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() > 4096 {
            return Err(INVALID);
        }
        let flags: Vec<&str> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        let enabled: BTreeSet<_> = flags.iter().copied().collect();
        let has = |key: &str| enabled.contains(key);
        if enabled.len() != flags.len()
            || has("lti_full") && !has("lti")
            || has("branding") && !has("documents")
            || has("direct_accounts") && !(has("portal") && has("invite"))
            || has("relay") && !(has("delivery") && has("no_edge"))
            || has("no_edge") && !has("all_edge_handlers_native")
            || has("all_edge_handlers_native")
                && !GROUPS.iter().all(|(k, _)| *k == "no_edge" || has(k))
        {
            return Err(INVALID);
        }
        let groups: BTreeMap<_, _> = GROUPS
            .iter()
            .chain(DELIVERY)
            .copied()
            .filter(|(k, _)| has(k))
            .collect();
        if groups.len() != enabled.len() {
            return Err(INVALID);
        }
        serde_json::to_writer(io::stdout().lock(), &groups).map_err(|_| INVALID)
    }
}
pub(crate) mod health_policy {
    //! Shared validation for public Auth keys and internal REST capabilities.
    use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
    use serde_json::{Map, Value};
    use std::fmt;

    pub(super) const JWKS_LIMIT: usize = 2 * 1024 * 1024;
    pub(super) const REST_LIMIT: usize = 4096;
    const PRIVATE_FIELDS: &[&str] = &["d", "k", "p", "q", "dp", "dq", "qi", "oth"];

    // Parse directly through a visitor: serde_json::Value alone silently keeps
    // the last occurrence of a member, including escaped spellings of a key.
    struct Unique(Value);

    impl<'de> Deserialize<'de> for Unique {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            deserializer.deserialize_any(UniqueVisitor)
        }
    }

    struct UniqueVisitor;

    impl<'de> Visitor<'de> for UniqueVisitor {
        type Value = Unique;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("JSON without duplicate object members")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut values: A) -> Result<Unique, A::Error> {
            let mut object = Map::new();
            while let Some(key) = values.next_key::<String>()? {
                if object.contains_key(&key) {
                    return Err(de::Error::custom("duplicate object member"));
                }
                object.insert(key, values.next_value::<Unique>()?.0);
            }
            Ok(Unique(Value::Object(object)))
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut values: A) -> Result<Unique, A::Error> {
            let mut array = Vec::new();
            while let Some(value) = values.next_element::<Unique>()? {
                array.push(value.0);
            }
            Ok(Unique(Value::Array(array)))
        }

        fn visit_str<E: de::Error>(self, value: &str) -> Result<Unique, E> {
            Ok(Unique(Value::String(value.to_owned())))
        }

        fn visit_bool<E: de::Error>(self, value: bool) -> Result<Unique, E> {
            Ok(Unique(Value::Bool(value)))
        }

        fn visit_i64<E: de::Error>(self, value: i64) -> Result<Unique, E> {
            Ok(Unique(Value::from(value)))
        }

        fn visit_u64<E: de::Error>(self, value: u64) -> Result<Unique, E> {
            Ok(Unique(Value::from(value)))
        }

        fn visit_f64<E: de::Error>(self, value: f64) -> Result<Unique, E> {
            Ok(Unique(Value::from(value)))
        }

        fn visit_unit<E: de::Error>(self) -> Result<Unique, E> {
            Ok(Unique(Value::Null))
        }
    }

    fn bounded_json(body: &[u8], limit: usize) -> Option<Value> {
        if body.len() > limit {
            return None;
        }
        serde_json::from_slice::<Unique>(body)
            .ok()
            .map(|value| value.0)
    }

    pub(crate) fn public_jwks(body: &[u8]) -> bool {
        bounded_json(body, JWKS_LIMIT).is_some_and(|value| {
            value
                .get("keys")
                .and_then(Value::as_array)
                .is_some_and(|keys| {
                    !keys.is_empty()
                        && keys.iter().all(|key| {
                            key.as_object().is_some_and(|fields| {
                                matches!(
                                    fields.get("kty").and_then(Value::as_str),
                                    Some("EC" | "RSA" | "OKP")
                                ) && !PRIVATE_FIELDS
                                    .iter()
                                    .any(|field| fields.contains_key(*field))
                            })
                        })
                })
        })
    }

    pub(crate) fn internal_rest_ready(body: &[u8]) -> bool {
        bounded_json(body, REST_LIMIT).is_some_and(|value| {
            value.get("edition").and_then(Value::as_str) == Some("internal")
                && value.get("licence_status").and_then(Value::as_str) == Some("not-required")
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn public_jwks_accepts_supported_minimal_keys_and_bounded_metadata() {
            let jwks = br#"{"keys":[{"kty":"EC"},{"kty":"RSA","n":"AQ"},{"kty":"OKP"}],"meta":{"active":true,"versions":[1,-2,3.5,null]}}"#;
            assert!(public_jwks(jwks));
            let mut padded = jwks.to_vec();
            padded.resize(JWKS_LIMIT, b' ');
            assert!(public_jwks(&padded));
            padded.push(b' ');
            assert!(!public_jwks(&padded));
        }

        #[test]
        fn public_jwks_rejects_private_or_ambiguous_documents() {
            for body in [
                r#"{"keys":[]}"#,
                r#"{"keys":[null]}"#,
                r#"{"keys":[{"kty":"oct"}]}"#,
                r#"{"keys":[{"kty":false}]}"#,
                r#"{"keys":[{"kty":"EC","kty":"RSA"}]}"#,
                r#"{"keys":[],"\u006beys":[{"kty":"EC"}]}"#,
                r#"{"keys":[{"kty":"EC","meta":{"x":1,"x":2}}]}"#,
                r#"{"keys":[{"kty":"EC","\u0064":null}]}"#,
                r#"{"keys":[{"kty":"EC"}]} trailing"#,
            ] {
                assert!(!public_jwks(body.as_bytes()), "{body}");
            }
            for field in PRIVATE_FIELDS {
                let body = format!(r#"{{"keys":[{{"kty":"RSA","{field}":null}}]}}"#);
                assert!(!public_jwks(body.as_bytes()), "{field}");
            }
            assert!(!public_jwks(b"\xff"));
        }

        #[test]
        fn rest_requires_internal_capabilities_within_the_byte_limit() {
            let rest = br#"{"edition":"internal","licence_status":"not-required","features":[]}"#;
            let mut padded = rest.to_vec();
            padded.resize(REST_LIMIT, b' ');
            assert!(internal_rest_ready(&padded));
            padded.push(b' ');
            assert!(!internal_rest_ready(&padded));
            for body in [
                r#"{"edition":"internal"}"#,
                r#"{"edition":"external","licence_status":"not-required"}"#,
                r#"{"edition":"internal","licence_status":null}"#,
                r#"{"edition":"external","edition":"internal","licence_status":"not-required"}"#,
                r#"[{"edition":"internal","licence_status":"not-required"}]"#,
            ] {
                assert!(!internal_rest_ready(body.as_bytes()), "{body}");
            }
        }
    }
}
mod history_dao;
#[cfg(target_os = "linux")]
mod host_files;
#[cfg(target_os = "linux")]
mod host_services;
pub(crate) mod ingress;
#[cfg(target_os = "linux")]
pub(crate) mod monitor;
pub(crate) mod ownership;
pub(crate) mod preflight;
mod provision;
pub(crate) mod publication;
pub(crate) mod push;
pub(crate) mod recovery_key;
pub(crate) mod relay_env;
pub(crate) mod release_health {
    //! Offline health gate for a staged release. No network access, API keys,
    //! container logs, environment variables or operator-supplied service lists.
    use super::health_policy::{internal_rest_ready, public_jwks};
    use serde::Deserialize;
    use std::{
        collections::BTreeSet,
        io::{self, Read},
    };

    const INVALID: &str = "invalid release health evidence";
    const MAX: u64 = 13 * 1024 * 1024;
    const REQUIRED: [&str; 8] = [
        "/luminovia-supabase-auth-1",
        "/luminovia-supabase-rest-1",
        "/luminovia-supabase-realtime-1",
        "/luminovia-supabase-storage-1",
        "/luminovia-supabase-api-gw-1",
        "/luminovia-supabase-db-1",
        "/luminovia-supabase-mailpit-1",
        "/luminovia-portal-web-1",
    ];
    const EDGE: &str = "/luminovia-supabase-functions-1";
    const RELAY: &str = "/luminovia-supabase-mail-relay-1";

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Evidence {
        edge: bool,
        relay: bool,
        containers: Vec<Container>,
        jwks: String,
        capabilities: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Container {
        name: String,
        running: bool,
        paused: bool,
        oom: bool,
        restarting: bool,
        health: String,
    }

    fn assess(evidence: Evidence) -> &'static str {
        let mut expected = BTreeSet::from(REQUIRED);
        if evidence.edge {
            expected.insert(EDGE);
        }
        if evidence.relay {
            expected.insert(RELAY);
        }
        for state in evidence.containers {
            if !expected.remove(state.name.as_str())
                || !state.running
                || state.paused
                || state.oom
                || state.restarting
                || !(state.health == "healthy"
                    || (state.name == "/luminovia-portal-web-1" && state.health.is_empty()))
            {
                return "runtime_container_health_failed";
            }
        }
        if !expected.is_empty() {
            return "runtime_container_health_failed";
        }
        if !public_jwks(evidence.jwks.as_bytes()) {
            return "private_signing_material_in_public_jwks";
        }
        if !internal_rest_ready(evidence.capabilities.as_bytes()) {
            return "public_rest_health_failed";
        }
        "native-health-v1"
    }

    pub(crate) fn run() -> Result<(), &'static str> {
        let mut bytes = Vec::new();
        io::stdin()
            .take(MAX + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() as u64 > MAX {
            return Err(INVALID);
        }
        let evidence = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        println!("{}", assess(evidence));
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn healthy(edge: bool, relay: bool) -> Evidence {
            let containers = REQUIRED
                .into_iter()
                .chain(edge.then_some(EDGE))
                .chain(relay.then_some(RELAY))
                .map(|name| Container {
                    name: name.into(),
                    running: true,
                    paused: false,
                    oom: false,
                    restarting: false,
                    health: if name.contains("portal-web") {
                        String::new()
                    } else {
                        "healthy".into()
                    },
                })
                .collect();
            Evidence {
                edge,
                relay,
                containers,
                jwks: r#"{"keys":[{"kty":"EC"}]}"#.into(),
                capabilities: r#"{"edition":"internal","licence_status":"not-required"}"#.into(),
            }
        }
        #[test]
        fn exact_container_contract_per_profile() {
            for edge in [false, true] {
                for relay in [false, true] {
                    assert_eq!(assess(healthy(edge, relay)), "native-health-v1");
                    let mut missing = healthy(edge, relay);
                    missing.containers.pop();
                    assert_eq!(assess(missing), "runtime_container_health_failed");
                    let mut duplicate = healthy(edge, relay);
                    duplicate.containers[0].name = REQUIRED[1].into();
                    assert_eq!(assess(duplicate), "runtime_container_health_failed");
                }
            }
        }
        #[test]
        fn rejects_bad_state_and_responses() {
            for i in 0..6 {
                let mut probe = healthy(false, false);
                let first = &mut probe.containers[0];
                match i {
                    0 => first.paused = true,
                    1 => first.oom = true,
                    2 => first.restarting = true,
                    3 => first.running = false,
                    4 => first.health.clear(),
                    _ => probe.containers[7].health = "unhealthy".into(),
                }
                assert_eq!(assess(probe), "runtime_container_health_failed");
            }
            let mut probe = healthy(false, false);
            probe.jwks = r#"{"keys":[{"kty":"RSA","d":"private"}]}"#.into();
            assert_eq!(assess(probe), "private_signing_material_in_public_jwks");
            let mut probe = healthy(false, false);
            probe.capabilities = "{}".into();
            assert_eq!(assess(probe), "public_rest_health_failed");
        }
    }
}
#[cfg(target_os = "linux")]
pub(crate) mod reset_live;
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod restore_ops;
mod retention;
pub(crate) mod runtime_images;
mod schedule_dao;
mod scheduler;
pub(crate) mod setup;
pub(crate) use provision::emit;

use jiff::{SignedDuration, Timestamp};
use sqlx::{Connection, PgConnection, postgres::PgConnectOptions};
use std::{env, time::Duration};

type Result<T> = std::result::Result<T, sqlx::Error>;
const LOGIN: &str = "luminovia_maintenance";
const JOBS: [(&str, i64, &str); 4] = [
    (
        "administration-activity",
        15,
        "prune_administration_activity",
    ),
    ("chat", 5, "prune_chat_messages"),
    ("login-attempt", 5, "prune_login_attempt_budget"),
    (
        "company-course-webhook",
        15,
        "prune_company_course_webhook_deliveries",
    ),
];

fn refused() -> sqlx::Error {
    sqlx::Error::Protocol("invalid maintenance state".into())
}

pub(crate) async fn tick() -> std::result::Result<(), &'static str> {
    if env::var("LUMINOVIA_MAINTENANCE").as_deref() != Ok("retention-v1") {
        return Err("maintenance disabled");
    }
    let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
    installation
        .parse::<luminovia_domain::identifiers::UserId>()
        .map_err(|_| "invalid installation")?;
    let options = luminovia_db::storage::options(
        [
            env::var_os("LUMINOVIA_INVOICE_DB_SOCKET"),
            env::var_os("LUMINOVIA_INVOICE_DB_DATABASE"),
            Some(LOGIN.into()),
            env::var_os("LUMINOVIA_MAINTENANCE_DB_PASSWORD_FILE"),
        ],
        "invalid maintenance database settings",
    )?;
    // Start the jobs together so a busy chat batch cannot push the other jobs
    // out of their scheduled minute. Each timed-out connection rolls back its own slot.
    let mut pending = tokio::task::JoinSet::new();
    // All jobs share the same tick, including at minute boundaries. Avoid
    // connecting and taking locks for jobs that are not due.
    let now = Timestamp::now();
    let slot = now.as_second().div_euclid(60);
    for (job, minutes, _) in JOBS {
        if slot.rem_euclid(minutes) != 0 {
            continue;
        }
        let options = options.clone();
        let installation = installation.clone();
        pending.spawn(async move {
            (
                job,
                tokio::time::timeout(
                    Duration::from_secs(50),
                    run(&options, &installation, job, now, slot),
                )
                .await,
            )
        });
    }
    let mut result = Ok(());
    while let Some(outcome) = pending.join_next().await {
        match outcome {
            Ok((job, Ok(Ok(Some(n))))) => println!("{job} {n}"),
            Ok((_, Ok(Ok(None)))) => {}
            Ok((job, _)) => {
                eprintln!("{job} unavailable");
                result = Err("retention tick incomplete");
            }
            Err(_) => result = Err("retention tick interrupted"),
        }
    }
    result
}

async fn administration(db: &mut PgConnection, now: Timestamp) -> Result<u64> {
    let removed = dao::prune(db, Batch::Activity, cutoff(now, 720)?).await?;
    dao::prune(db, Batch::Plans, now.to_string()).await?;
    dao::prune(db, Batch::Permits, now.to_string()).await?;
    Ok(removed)
}

enum TransactionProfile {
    Retention,
    Delivery,
    AuthEvents,
    Push,
}
async fn run(
    options: &PgConnectOptions,
    installation: &str,
    job: &str,
    now: Timestamp,
    slot: i64,
) -> Result<Option<u64>> {
    let mut connection = PgConnection::connect_with(options).await?;
    let mut tx = TransactionProfile::Retention
        .start(&mut connection, LOGIN)
        .await?;
    let db = &mut *tx;
    let (ready, last) = dao::begin(db, installation, job).await?;
    if !ready {
        return Err(refused());
    }
    if last.is_none_or(|last| last >= slot) {
        return Ok(None);
    }
    let removed = match job {
        "administration-activity" => administration(db, now).await?,
        "login-attempt" => dao::prune(db, Batch::Attempts, cutoff(now, 1)?).await?,
        "company-course-webhook" => dao::prune(db, Batch::Webhooks, cutoff(now, 720)?).await?,
        "chat" => match chat::run(db, now).await? {
            Some(n) => n,
            None => return Ok(None),
        },
        _ => return Err(refused()),
    };
    dao::mark(db, job, slot).await?;
    tx.commit().await?;
    Ok(Some(removed))
}
fn cutoff(now: Timestamp, hours: i64) -> Result<String> {
    now.checked_sub(SignedDuration::from_hours(hours))
        .map(|t| t.to_string())
        .map_err(|_| refused())
}

fn timestamp(input: &str) -> Result<Timestamp> {
    let now = input
        .strip_suffix("+00")
        .ok_or_else(refused)?
        .replace(' ', "T");
    format!("{now}Z")
        .parse::<Timestamp>()
        .map_err(|_| refused())
}
