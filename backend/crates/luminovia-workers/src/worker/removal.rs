//! Private removal coordinator. The review and execution pools never share
//! credentials. HMAC transport alone does not grant account authority.
use super::dispatch::{ACCESS, Reply, STORAGE, code, db};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use luminovia_auth::account_auth;
use luminovia_db::invoice_repository::{
    DeletionReviewRequest, InvoiceRepository, PortalRequest, ReadError, removal,
};
use luminovia_domain::{deletion_worker::DeletionStatus, identifiers::UserId};
use reqwest::{Client, StatusCode, Url, header::HeaderValue};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const MISCONFIGURED: &str = "invalid removal worker configuration";
const BAD: &str = "22023";
const MAX_TOKEN_BYTES: usize = 16 * 1024;

pub(super) struct Worker {
    repository: InvoiceRepository,
    pool: PgPool,
    storage: removal::ObjectStorage,
    storage_expires_at: Option<u64>,
    client: Client,
    endpoint: Url,
    key: HeaderValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    token: &'a str,
    args: Value,
    #[serde(default)]
    accounts: bool,
    #[serde(default)]
    templates_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Execution {
    p_operation_id: String,
}

struct Plan {
    actor: HeaderValue,
    args: Value,
    path: &'static str,
}

fn private_file(path: &Path) -> Result<Zeroizing<String>, &'static str> {
    let metadata = fs::symlink_metadata(path).map_err(|_| MISCONFIGURED)?;
    if !path.is_absolute()
        || !metadata.is_file()
        || metadata.permissions().mode() & 0o077 != 0
        || !(1..=MAX_TOKEN_BYTES as u64 + 2).contains(&metadata.len())
    {
        return Err(MISCONFIGURED);
    }
    let mut value = Zeroizing::new(fs::read_to_string(path).map_err(|_| MISCONFIGURED)?);
    let len = value.trim_end_matches(['\n', '\r']).len();
    value.truncate(len);
    if value.is_empty() || value.len() > MAX_TOKEN_BYTES {
        return Err(MISCONFIGURED);
    }
    Ok(value)
}

fn jwt_payload(token: &str) -> Option<&str> {
    if token.len() > MAX_TOKEN_BYTES {
        return None;
    }
    let mut parts = token.split('.');
    let [Some(header), Some(payload), Some(signature)] = [parts.next(), parts.next(), parts.next()]
    else {
        return None;
    };
    (parts.next().is_none()
        && [header, payload, signature].iter().all(|value| {
            !value.is_empty()
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }))
    .then_some(payload)
}

fn request(name: &str, body: &[u8]) -> Result<Plan, &'static str> {
    scoped_request(
        name,
        body,
        removal::templates_only(),
        removal::supports("account"),
    )
}

fn scoped_request(
    name: &str,
    body: &[u8],
    templates_only: bool,
    accounts: bool,
) -> Result<Plan, &'static str> {
    let path = match name {
        "deletion_preview" => "/rest/v1/rpc/deletion_preview",
        "deletion_confirm" => "/rest/v1/rpc/deletion_confirm",
        "deletion_execution" => "/rest/v1/rpc/deletion_execution",
        _ => removal::account_read_path(name).ok_or(ACCESS)?,
    };
    let envelope: Envelope<'_> = serde_json::from_slice(body).map_err(|_| BAD)?;
    // Never infer scope from an opaque confirmation or operation ID. Only
    // a matching native HTTP adapter can opt in to the restricted reads.
    if envelope.templates_only != templates_only
        || envelope.accounts != accounts
        || (templates_only && accounts)
        || (templates_only
            && matches!(name, "deletion_resources" | "deletion_preview")
            && envelope.args["p_kind"] != "course_template")
        || (!accounts
            && matches!(name, "deletion_resources" | "deletion_preview")
            && envelope.args["p_kind"] == "account")
    {
        return Err(ACCESS);
    }
    jwt_payload(envelope.token).ok_or(ACCESS)?;
    if !envelope.args.is_object() {
        return Err(BAD);
    }
    let bearer = Zeroizing::new(format!("Bearer {}", envelope.token));
    let mut actor = HeaderValue::from_str(&bearer).map_err(|_| ACCESS)?;
    actor.set_sensitive(true);
    Ok(Plan {
        actor,
        args: envelope.args,
        path,
    })
}

fn unix_seconds() -> Option<u64> {
    Some(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs())
}

fn storage_claims(token: &str) -> Option<u64> {
    #[derive(Deserialize)]
    struct Claims {
        role: String,
        exp: u64,
        nbf: Option<u64>,
    }
    let bytes = Zeroizing::new(URL_SAFE_NO_PAD.decode(jwt_payload(token)?).ok()?);
    let claims: Claims = serde_json::from_slice(&bytes).ok()?;
    // The operator installs a dedicated Storage policy and signs this JWT
    // locally. Supabase still validates its signature on each object request.
    let now = unix_seconds()?;
    if claims.role != "luminovia_removal_storage"
        || claims.exp <= now
        || claims.nbf.is_some_and(|start| start > now)
    {
        return None;
    }
    Some(claims.exp)
}

impl Worker {
    pub(super) async fn load(installation: &str) -> Result<Self, &'static str> {
        if env::var("LUMINOVIA_REMOVAL_ENABLED").as_deref() != Ok("1") {
            return Err(MISCONFIGURED);
        }
        let required = |key| env::var(key).map_err(|_| MISCONFIGURED);
        let auth_origin = required("LUMINOVIA_FINANCE_SUPABASE_URL")?;
        let endpoint = account_auth::endpoint(&auth_origin)
            .filter(|url| url.scheme() == "https" && url.path() == "/backend/")
            .ok_or(MISCONFIGURED)?;
        let key = account_auth::publishable_key(&required("LUMINOVIA_FINANCE_PUBLISHABLE_KEY")?)
            .ok_or(MISCONFIGURED)?;
        let client = account_auth::client().ok_or(MISCONFIGURED)?;
        let reader = db("INVOICE")?;
        let review = db("DELETION")?;
        let execute = db("REMOVAL")?;
        if reader.get_username() == review.get_username()
            || reader.get_username() == execute.get_username()
            || review.get_username() == execute.get_username()
        {
            return Err(MISCONFIGURED);
        }
        removal::approve(
            execute.get_username(),
            &required("LUMINOVIA_REMOVAL_FENCE_SHA256")?,
        )
        .map_err(|_| MISCONFIGURED)?;
        let (storage, storage_expires_at) = if removal::templates_only() {
            if env::var_os("LUMINOVIA_REMOVAL_STORAGE_TOKEN_FILE").is_some()
                || env::var_os("LUMINOVIA_REMOVAL_STORAGE_ORIGIN").is_some()
            {
                return Err(MISCONFIGURED);
            }
            (
                removal::ObjectStorage::templates().map_err(|_| MISCONFIGURED)?,
                None,
            )
        } else {
            let token_path =
                env::var_os("LUMINOVIA_REMOVAL_STORAGE_TOKEN_FILE").ok_or(MISCONFIGURED)?;
            let token = private_file(Path::new(&token_path))?;
            let expiry = storage_claims(&token).ok_or(MISCONFIGURED)?;
            let api = removal::ObjectStorage::new(
                &required("LUMINOVIA_REMOVAL_STORAGE_ORIGIN")?,
                &token,
                key.to_str().map_err(|_| MISCONFIGURED)?,
            )
            .map_err(|_| MISCONFIGURED)?;
            (api, Some(expiry))
        };
        let repository = InvoiceRepository::connect(reader, 2)
            .await
            .map_err(|_| MISCONFIGURED)?
            .with_deletion(review)
            .await
            .map_err(|_| MISCONFIGURED)?;
        let installation = installation.to_owned();
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .acquire_timeout(Duration::from_secs(2))
            .idle_timeout(Some(Duration::from_secs(60)))
            .max_lifetime(Some(Duration::from_secs(900)))
            .test_before_acquire(false)
            .after_connect(move |conn, _| {
                let installation = installation.clone();
                Box::pin(async move {
                    if removal::check_identity(conn, &installation).await.is_err()
                        || removal::verify(conn).await.is_err()
                        || removal::verify_storage(conn).await.is_err()
                    {
                        return Err(sqlx::Error::Protocol(
                            "invalid removal worker identity".into(),
                        ));
                    }
                    Ok(())
                })
            })
            .connect_with(execute)
            .await
            .map_err(|_| MISCONFIGURED)?;
        match env::var_os("LUMINOVIA_REMOVAL_ACCOUNT_ENABLED").as_deref() {
            None => {}
            Some(v) if v == "0" => {}
            Some(v) if v == "1" && !removal::templates_only() => {
                let mut db = pool.acquire().await.map_err(|_| MISCONFIGURED)?;
                removal::require_account_storage(&mut db)
                    .await
                    .map_err(|_| MISCONFIGURED)?;
                removal::configure(&mut db)
                    .await
                    .map_err(|_| MISCONFIGURED)?;
            }
            Some(_) => return Err(MISCONFIGURED),
        }
        Ok(Self {
            repository,
            pool,
            storage,
            storage_expires_at,
            client,
            endpoint,
            key,
        })
    }

    pub(super) async fn call(&self, installation: &str, name: &str, body: &[u8]) -> Reply {
        let request = request(name, body)?;
        let (session, _) = account_auth::authenticate(
            &self.client,
            &self.endpoint,
            &self.key,
            request.actor,
            false,
            true,
        )
        .await
        .map_err(|status| match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ACCESS,
            StatusCode::TOO_MANY_REQUESTS => "PT429",
            _ => STORAGE,
        })?;
        if let Some(path) = removal::account_read_path(name) {
            // Use only the authenticated reader. The executor's elevated
            // connection and its credentials are never used for discovery.
            let args = serde_json::to_vec(&request.args).map_err(|_| BAD)?;
            let read = PortalRequest::parse(path, &args).ok_or(BAD)?;
            let bytes = read
                .execute(&self.repository, session)
                .await
                .map_err(|e| match e {
                    ReadError::AuthenticatorRequired | ReadError::PasswordSetup => ACCESS,
                    other => code(other),
                })?;
            if bytes.len() > 1024 * 1024 {
                return Err(STORAGE);
            }
            let mut data: Value = serde_json::from_slice(&bytes).map_err(|_| STORAGE)?;
            if removal::templates_only() && name == "deletion_access" {
                data["kinds"]
                    .as_array_mut()
                    .ok_or(STORAGE)?
                    .retain(|kind| kind == "course_template");
            }
            if removal::templates_only() && name == "deletion_operations" {
                data["items"]
                    .as_array_mut()
                    .ok_or(STORAGE)?
                    .retain(|item| item["kind"] == "course_template");
            }
            if name == "account_me" {
                if !data.is_object() {
                    return Err(ACCESS);
                }
                return Ok(json!({"authenticated": true}));
            }
            return Ok(data);
        }
        if name == "deletion_execution" {
            let args: Execution = serde_json::from_value(request.args).map_err(|_| BAD)?;
            let id = args
                .p_operation_id
                .parse::<UserId>()
                .map_err(|_| BAD)?
                .to_string();
            self.check_installation(installation, false).await?;
            let result =
                removal::resume(&self.repository, &self.pool, &self.storage, &session, &id)
                    .await
                    .map_err(code)?;
            let status = match result.status {
                DeletionStatus::Completed => "completed",
                DeletionStatus::Pending => "pending",
                DeletionStatus::Failed => return Err(STORAGE),
            };
            self.notify_account_deleted(&result.kind, &result.id).await;
            return Ok(
                json!({"operation_id":result.operation_id,"kind":result.kind,"id":result.id,"status":status}),
            );
        }
        let args = serde_json::to_vec(&request.args).map_err(|_| BAD)?;
        let review = DeletionReviewRequest::parse(request.path, &args)
            .ok_or(BAD)?
            .for_removal(installation)
            .map_err(code)?;
        // Refuse to confirm a new fence when the approved executor or
        // installation is no longer available.
        if name == "deletion_confirm" {
            self.check_installation(installation, true).await?;
        }
        let bytes = self
            .repository
            .deletion_review(session, review)
            .await
            .map_err(code)?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| STORAGE)?;
        if name == "deletion_confirm"
            && let (Some(kind), Some(target_id)) = (value["kind"].as_str(), value["id"].as_str())
        {
            self.notify_account_deleted(kind, target_id).await;
        }
        Ok(value)
    }

    async fn notify_account_deleted(&self, kind: &str, id: &str) {
        if kind != "account" {
            return;
        }
        let Ok(target_user_id) = luminovia_domain::identifiers::uuid_lower(id) else {
            return;
        };
        account_auth::revoke_user(&target_user_id, false, true).await;
        if let Ok(mut conn) = self.pool.acquire().await {
            let _ = luminovia_db::storage::emit_pg_notify(
                &mut conn,
                "luminovia_auth_revoke",
                &format!("delete:{target_user_id}"),
            )
            .await;
        }
    }

    async fn check_installation(
        &self,
        installation: &str,
        check_fence: bool,
    ) -> Result<(), &'static str> {
        if !match self.storage_expires_at {
            Some(expiry) => unix_seconds().is_some_and(|now| now < expiry),
            None => removal::templates_only(),
        } {
            return Err(STORAGE);
        }
        let mut connection = self.pool.acquire().await.map_err(|_| STORAGE)?;
        removal::check_identity(&mut connection, installation)
            .await
            .map_err(code)?;
        removal::verify_storage(&mut connection)
            .await
            .map_err(code)?;
        if check_fence {
            removal::verify(&mut connection).await.map_err(code)?;
        }
        Ok(())
    }
}

#[test]
fn template_gateway_requires_matching_scope_and_never_accepts_account_requests() {
    let template = br#"{"token":"a.b.c","args":{},"templates_only":true}"#;
    let account = br#"{"token":"a.b.c","args":{},"accounts":true}"#;
    let mixed = br#"{"token":"a.b.c","args":{},"accounts":true,"templates_only":true}"#;
    let legacy = br#"{"token":"a.b.c","args":{}}"#;
    for name in [
        "account_me",
        "deletion_access",
        "deletion_operations",
        "deletion_confirm",
        "deletion_execution",
    ] {
        assert!(scoped_request(name, template, true, false).is_ok());
        assert!(scoped_request(name, account, false, true).is_ok());
        for body in [account.as_slice(), mixed.as_slice(), legacy.as_slice()] {
            assert!(scoped_request(name, body, true, false).is_err());
        }
        assert!(scoped_request(name, template, false, true).is_err());
        assert!(scoped_request(name, template, false, false).is_err());
        assert!(scoped_request(name, mixed, true, true).is_err());
    }
    for name in ["deletion_resources", "deletion_preview"] {
        for kind in ["course_template", "account", "document", "course_run"] {
            let body = serde_json::to_vec(
                &json!({"token":"a.b.c","args":{"p_kind":kind},"templates_only":true}),
            )
            .unwrap();
            assert_eq!(
                scoped_request(name, &body, true, false).is_ok(),
                kind == "course_template"
            );
        }
    }
    assert!(scoped_request("account_me", legacy, false, false).is_ok());
    assert!(scoped_request("deletion_access", legacy, false, false).is_ok());
    assert!(scoped_request("deletion_operations", legacy, false, false).is_ok());
    assert!(scoped_request("deletion_confirm", legacy, false, false).is_ok());
    let run_preview =
        serde_json::to_vec(&json!({"token":"a.b.c","args":{"p_kind":"course_run"}})).unwrap();
    let acct_preview =
        serde_json::to_vec(&json!({"token":"a.b.c","args":{"p_kind":"account"}})).unwrap();
    assert!(scoped_request("deletion_preview", &run_preview, false, false).is_ok());
    assert!(scoped_request("deletion_preview", &acct_preview, false, false).is_err());
    assert!(scoped_request("deletion_resources", &acct_preview, false, false).is_err());
}
