//! HTTP client and Auth/PostgREST/Storage persistence probe body.
//!
//! Separated from `persistence.rs` to keep each module focused and under 600 lines.

use super::super::local_ops::read_env_file;
use super::{RuntimeError, RuntimeErrorKind};
use jiff::{SignedDuration, Timestamp};
use reqwest::{Client, Method};
use serde_json::{Value, json};
use std::future::Future;
use std::path::Path;

#[derive(Clone)]
pub(super) struct ApiCtx {
    pub client: Client,
    pub base_url: String,
    pub api_key: String,
    pub bearer: String,
}

impl ApiCtx {
    pub fn with_bearer(&self, api_key: &str, bearer: &str) -> Self {
        Self {
            client: self.client.clone(),
            base_url: self.base_url.clone(),
            api_key: api_key.to_owned(),
            bearer: bearer.to_owned(),
        }
    }

    async fn send_raw(
        &self,
        method: Method,
        path: &str,
        body: RequestBody<'_>,
        extra_headers: &[(&str, &str)],
        label: &str,
    ) -> Result<Vec<u8>, RuntimeError> {
        let endpoint = format!("{}{path}", self.base_url.trim_end_matches('/'));
        let mut builder = self
            .client
            .request(method, &endpoint)
            .header("apikey", &self.api_key)
            .header("Authorization", format!("Bearer {}", self.bearer));
        for &(k, v) in extra_headers {
            builder = builder.header(k, v);
        }
        builder = match body {
            RequestBody::None => builder,
            RequestBody::Json(b) => builder.json(b),
            RequestBody::Bytes { data, content_type } => {
                if let Some(ct) = content_type {
                    builder = builder.header("Content-Type", ct);
                }
                builder.body(data)
            }
        };
        let resp = builder
            .send()
            .await
            .map_err(|e| RuntimeError::new(RuntimeErrorKind::Http, format!("{label}: {e}")))?;
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| RuntimeError::new(RuntimeErrorKind::Http, format!("{label}: {e}")))?;
        if !status.is_success() {
            let txt = String::from_utf8_lossy(&bytes);
            return Err(RuntimeError::new(
                RuntimeErrorKind::Http,
                format!("{label}: HTTP {status} {txt}"),
            ));
        }
        Ok(bytes.to_vec())
    }

    pub async fn json_req(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        extra_headers: &[(&str, &str)],
        label: &str,
    ) -> Result<Value, RuntimeError> {
        let body = body.map_or(RequestBody::None, RequestBody::Json);
        let bytes = self
            .send_raw(method, path, body, extra_headers, label)
            .await?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes)
            .map_err(|e| RuntimeError::new(RuntimeErrorKind::Http, format!("{label}: {e}")))
    }

    pub async fn bytes_req(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        content_type: Option<&str>,
        label: &str,
    ) -> Result<Vec<u8>, RuntimeError> {
        let body = match body {
            Some(data) => RequestBody::Bytes { data, content_type },
            None => RequestBody::None,
        };
        self.send_raw(method, path, body, &[], label).await
    }
}

enum RequestBody<'a> {
    None,
    Json(&'a Value),
    Bytes {
        data: Vec<u8>,
        content_type: Option<&'a str>,
    },
}

pub(super) struct ProbeState {
    pub user_id: Option<String>,
    pub storage_created: bool,
    pub fixture_profile: Option<Value>,
    pub fixture_expertise: Option<Vec<Value>>,
}

async fn sign_in_with_password(
    anon: &ApiCtx,
    email: &str,
    password: &str,
    label: &str,
) -> Result<ApiCtx, RuntimeError> {
    let body = anon
        .json_req(
            Method::POST,
            "/auth/v1/token?grant_type=password",
            Some(&json!({ "email": email, "password": password })),
            &[],
            label,
        )
        .await?;
    let token = body
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            RuntimeError::new(RuntimeErrorKind::Http, format!("{label}: missing token"))
        })?;
    Ok(anon.with_bearer(&anon.api_key, token))
}

async fn check_test_mode_seed_preservation<FRun, FutRun>(
    checkout: &Path,
    service: &ApiCtx,
    initial_e2e_password: &str,
    payload: &str,
    state: &mut ProbeState,
    run_ops: &mut FRun,
) -> Result<(), RuntimeError>
where
    FRun: FnMut(Vec<String>) -> FutRun,
    FutRun: Future<Output = Result<(), RuntimeError>>,
{
    let listed = service
        .json_req(
            Method::GET,
            "/auth/v1/admin/users?page=1&per_page=1000",
            None,
            &[],
            "Read isolated fixtures",
        )
        .await?;
    let fixture_id = listed
        .get("users")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter().find(|u| {
                u.get("email").and_then(Value::as_str) == Some("lecturer11@example.invalid")
            })
        })
        .and_then(|u| u.get("id"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            RuntimeError::new(
                RuntimeErrorKind::Verification,
                "Missing lecturer11@example.invalid fixture account",
            )
        })?
        .to_owned();

    let profile = service
        .json_req(
            Method::GET,
            &format!("/rest/v1/profiles?select=*&id=eq.{fixture_id}"),
            None,
            &[("Accept", "application/vnd.pgrst.object+json")],
            "Read isolated fixture profile",
        )
        .await?;
    state.fixture_profile = Some(profile);

    let expertise_val = service
        .json_req(
            Method::GET,
            &format!("/rest/v1/lecturer_topics?select=*&user_id=eq.{fixture_id}"),
            None,
            &[],
            "Read isolated fixture verification",
        )
        .await?;
    state.fixture_expertise = Some(expertise_val.as_array().cloned().unwrap_or_default());

    service
        .json_req(
            Method::PATCH,
            &format!("/rest/v1/profiles?id=eq.{fixture_id}"),
            Some(&json!({
                "bio_de": payload,
                "active": false,
                "time_zone": "Australia/Brisbane",
            })),
            &[],
            "Edit isolated fixture and suspend access",
        )
        .await?;

    service
        .json_req(
            Method::PATCH,
            &format!("/rest/v1/lecturer_topics?user_id=eq.{fixture_id}"),
            Some(&json!({ "verified": false, "valid_until": Value::Null })),
            &[],
            "Revoke isolated fixture expertise",
        )
        .await?;

    run_ops(vec!["--local-env".to_owned()]).await?;
    run_ops(vec!["--local-seed".to_owned()]).await?;

    let updated_pw = read_env_file(&checkout.join(".env.test.local"))
        .get("E2E_PASSWORD")
        .cloned()
        .unwrap_or_default();
    if updated_pw != initial_e2e_password {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            "Bootstrap password did not stay stable",
        ));
    }

    let untouched = service
        .json_req(
            Method::GET,
            &format!("/rest/v1/profiles?select=bio_de,active,time_zone&id=eq.{fixture_id}"),
            None,
            &[("Accept", "application/vnd.pgrst.object+json")],
            "Check insert-only seed preservation",
        )
        .await?;
    if untouched.get("bio_de").and_then(Value::as_str) != Some(payload)
        || untouched.get("active").and_then(Value::as_bool) != Some(false)
        || untouched.get("time_zone").and_then(Value::as_str) != Some("Australia/Brisbane")
    {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            "Insert-only seed did not preserve edited profile fixture",
        ));
    }

    let unchanged_val = service
        .json_req(
            Method::GET,
            &format!(
                "/rest/v1/lecturer_topics?select=verified,valid_until&user_id=eq.{fixture_id}"
            ),
            None,
            &[],
            "Check verification preservation",
        )
        .await?;
    let unchanged = unchanged_val
        .as_array()
        .ok_or_else(|| RuntimeError::new(RuntimeErrorKind::Verification, "Expected topic array"))?;
    if !unchanged.iter().all(|topic| {
        topic.get("verified").and_then(Value::as_bool) == Some(false)
            && topic.get("valid_until").is_some_and(Value::is_null)
    }) {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            "Revoked lecturer verification was overwritten",
        ));
    }

    println!(
        "PASS: repeated environment generation and explicit seed preserve fixture password, edited profile, suspension and revoked verification."
    );
    Ok(())
}

/// Per-run identifiers and fixture values for one persistence probe.
pub(super) struct ProbeFixture<'a> {
    pub(super) initial_e2e_password: &'a str,
    pub(super) id: &'a str,
    pub(super) bucket: &'a str,
    pub(super) payload: &'a str,
}

pub(super) async fn run_probe_body<FRun, FutRun>(
    checkout: &Path,
    service: &ApiCtx,
    anon: &ApiCtx,
    fixture: ProbeFixture<'_>,
    state: &mut ProbeState,
    run_ops: &mut FRun,
) -> Result<(), RuntimeError>
where
    FRun: FnMut(Vec<String>) -> FutRun,
    FutRun: Future<Output = Result<(), RuntimeError>>,
{
    let ProbeFixture {
        initial_e2e_password,
        id,
        bucket,
        payload,
    } = fixture;
    if std::env::var("PORTAL_TEST_MODE").as_deref() == Ok("1") {
        check_test_mode_seed_preservation(
            checkout,
            service,
            initial_e2e_password,
            payload,
            state,
            run_ops,
        )
        .await?;
    }

    let email = format!("persistence-{id}@example.invalid");
    let password = format!("Persist!{id}Aa9");

    let created = service
        .json_req(
            Method::POST,
            "/auth/v1/admin/users",
            Some(&json!({ "email": email, "password": password, "email_confirm": true })),
            &[],
            "Create isolated persistence account",
        )
        .await?;
    let user_id = created
        .get("id")
        .or_else(|| created.get("user").and_then(|u| u.get("id")))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            RuntimeError::new(
                RuntimeErrorKind::Http,
                "Create isolated persistence account missing user id",
            )
        })?
        .to_owned();
    state.user_id = Some(user_id.clone());

    service
        .json_req(
            Method::PATCH,
            &format!("/rest/v1/profiles?id=eq.{user_id}"),
            Some(&json!({
                "display_name": format!("Fictional persistence check {id}"),
                "bio_de": payload,
                "bio_en": "Fictional persistence probe",
                "time_zone": "Australia/Brisbane",
            })),
            &[],
            "Set persisted profile",
        )
        .await?;

    service
        .json_req(
            Method::POST,
            "/rest/v1/user_roles",
            Some(&json!({ "user_id": user_id, "role": "lecturer" })),
            &[],
            "Set local role",
        )
        .await?;

    let starts = Timestamp::now()
        .checked_add(SignedDuration::from_hours(400 * 24))
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e.to_string()))?;
    let ends = starts
        .checked_add(SignedDuration::from_hours(1))
        .map_err(|e| RuntimeError::new(RuntimeErrorKind::InvalidInput, e.to_string()))?;

    let event = service
        .json_req(
            Method::POST,
            "/rest/v1/personal_events",
            Some(&json!({
                "user_id": user_id,
                "title": payload,
                "starts_at": starts.to_string(),
                "ends_at": ends.to_string(),
                "time_zone": "Australia/Brisbane",
            })),
            &[
                ("Prefer", "return=representation"),
                ("Accept", "application/vnd.pgrst.object+json"),
            ],
            "Set private appointment",
        )
        .await?;
    let event_id = event
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| RuntimeError::new(RuntimeErrorKind::Http, "Created event missing id"))?
        .to_owned();

    let _actor =
        sign_in_with_password(anon, &email, &password, "Sign in persistence account").await?;

    service
        .json_req(
            Method::POST,
            "/storage/v1/bucket",
            Some(&json!({ "id": bucket, "name": bucket, "public": false })),
            &[],
            "Create private persistence bucket",
        )
        .await?;
    state.storage_created = true;

    service
        .bytes_req(
            Method::POST,
            &format!("/storage/v1/object/{bucket}/marker.txt"),
            Some(payload.as_bytes().to_vec()),
            Some("text/plain"),
            "Store actual object bytes",
        )
        .await?;

    run_ops(vec!["--portal".to_owned(), "restart".to_owned()]).await?;

    let next = sign_in_with_password(
        anon,
        &email,
        &password,
        "Original password still works after restart",
    )
    .await?;

    let profile = next
        .json_req(
            Method::GET,
            &format!("/rest/v1/profiles?select=bio_de,time_zone&id=eq.{user_id}"),
            None,
            &[("Accept", "application/vnd.pgrst.object+json")],
            "Read persisted private profile",
        )
        .await?;
    if profile.get("bio_de").and_then(Value::as_str) != Some(payload)
        || profile.get("time_zone").and_then(Value::as_str) != Some("Australia/Brisbane")
    {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            "Persisted private profile mismatch after restart",
        ));
    }

    let saved_event = next
        .json_req(
            Method::GET,
            &format!("/rest/v1/personal_events?select=title&id=eq.{event_id}"),
            None,
            &[("Accept", "application/vnd.pgrst.object+json")],
            "Read persisted private appointment",
        )
        .await?;
    if saved_event.get("title").and_then(Value::as_str) != Some(payload) {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            "Persisted private appointment mismatch after restart",
        ));
    }

    let user_info = next
        .json_req(
            Method::GET,
            "/auth/v1/user",
            None,
            &[],
            "Confirm no MFA factors",
        )
        .await?;
    if user_info
        .get("factors")
        .and_then(Value::as_array)
        .is_some_and(|f| !f.is_empty())
    {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            "Expected zero MFA factors on persistence account",
        ));
    }

    let downloaded = service
        .bytes_req(
            Method::GET,
            &format!("/storage/v1/object/{bucket}/marker.txt"),
            None,
            None,
            "Download persisted actual object",
        )
        .await?;
    if downloaded.as_slice() != payload.as_bytes() {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            "Downloaded persisted Storage object bytes differ",
        ));
    }

    let bucket_meta = service
        .json_req(
            Method::GET,
            &format!("/storage/v1/bucket/{bucket}"),
            None,
            &[],
            "Read persisted bucket policy",
        )
        .await?;
    if bucket_meta.get("public").and_then(Value::as_bool) != Some(false) {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            "Persisted bucket policy is not private",
        ));
    }

    println!(
        "PASS: actual stop/start preserves password-only Auth, edited profile/timezone, private appointment and private Storage object bytes; no MFA factors are present."
    );
    Ok(())
}
