//! Loopback-only browser entry point and detached worker for local Docker reset.
//!
//! Ported from:
//! - `scripts/admin-local-reset.mjs`
//! - `scripts/admin-local-reset-worker.mjs`
//! - `scripts/admin-local-reset.test.mjs`

use super::local_ops::{
    local_reset_target, private_directory, private_write, read_local_reset_receipt,
    run_reset_with_confirm,
};
use luminovia_backend::identifiers::UserId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::future::Future;
use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;
use std::time::Duration;

pub const LOCAL_RESET_PATH: &str = "/__portal/local-reset";

/// Minimal HTTP response abstraction so `authorize_reset` can be tested offline.
#[derive(Clone, Debug)]
pub struct AuthResponse {
    pub status: u16,
    pub body: Value,
}

impl AuthResponse {
    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Request parameters passed to the injectable Auth transport.
#[derive(Clone, Debug)]
pub struct AuthRequest<'a> {
    pub url: String,
    pub method: &'a str,
    pub apikey: &'a str,
    pub authorization: String,
    pub body: Option<Value>,
    pub timeout: Duration,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ResetBody {
    pub confirmation: String,
    pub password: String,
}

/// Validates the browser POST JSON body for local reset.
pub fn parse_reset_body(raw: &[u8]) -> Option<ResetBody> {
    if raw.len() > 4096 {
        return None;
    }
    let body: ResetBody = serde_json::from_slice(raw).ok()?;
    if body.confirmation != "DELETE" || body.password.is_empty() || body.password.len() > 1024 {
        return None;
    }
    Some(body)
}

/// Extracts the bearer token from an `Authorization: Bearer <token>` header.
pub fn extract_bearer_token(header: &str) -> Option<&str> {
    let token = header.strip_prefix("Bearer ")?;
    if !token.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        Some(token)
    } else {
        None
    }
}

/// Verifies whether a remote socket address is a supported loopback address.
pub fn is_loopback_remote_addr(addr: &str) -> bool {
    matches!(addr, "127.0.0.1" | "::1" | "::ffff:127.0.0.1")
}

/// Verify the current browser user and independently reauthenticate the same identity.
pub async fn authorize_reset<F, Fut>(
    api: &str,
    key: &str,
    browser_token: &str,
    password: &str,
    mut request: F,
) -> bool
where
    F: FnMut(AuthRequest<'_>) -> Fut,
    Fut: Future<Output = Result<AuthResponse, String>>,
{
    async fn auth_call<F, Fut>(
        request: &mut F,
        api: &str,
        key: &str,
        pathname: &str,
        token: &str,
        body: Option<Value>,
    ) -> Option<Value>
    where
        F: FnMut(AuthRequest<'_>) -> Fut,
        Fut: Future<Output = Result<AuthResponse, String>>,
    {
        let method = if body.is_none() { "GET" } else { "POST" };
        let res = request(AuthRequest {
            url: format!("{api}{pathname}"),
            method,
            apikey: key,
            authorization: format!("Bearer {token}"),
            body,
            timeout: Duration::from_secs(10),
        })
        .await
        .ok()?;
        if res.is_ok() { Some(res.body) } else { None }
    }

    async fn active_admin<F, Fut>(
        request: &mut F,
        api: &str,
        key: &str,
        token: &str,
        id: &str,
    ) -> bool
    where
        F: FnMut(AuthRequest<'_>) -> Fut,
        Fut: Future<Output = Result<AuthResponse, String>>,
    {
        if UserId::from_str(id).is_err() {
            return false;
        }
        let profile = auth_call(
            request,
            api,
            key,
            &format!("/rest/v1/profiles?select=active&id=eq.{id}"),
            token,
            None,
        )
        .await;
        let roles = auth_call(
            request,
            api,
            key,
            &format!("/rest/v1/user_roles?select=role&user_id=eq.{id}"),
            token,
            None,
        )
        .await;
        let is_active = profile
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|row| row.get("active"))
            .and_then(Value::as_bool)
            == Some(true);
        let is_admin = roles.as_ref().and_then(Value::as_array).is_some_and(|arr| {
            arr.iter()
                .any(|row| row.get("role").and_then(Value::as_str) == Some("admin"))
        });
        is_active && is_admin
    }

    let Some(actor) = auth_call(&mut request, api, key, "/auth/v1/user", browser_token, None).await
    else {
        return false;
    };
    let confirmed = actor
        .get("email_confirmed_at")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());
    let Some(actor_id) = actor.get("id").and_then(Value::as_str) else {
        return false;
    };
    let Some(actor_email) = actor.get("email").and_then(Value::as_str) else {
        return false;
    };
    if !confirmed || !active_admin(&mut request, api, key, browser_token, actor_id).await {
        return false;
    }

    let Some(signed_in) = auth_call(
        &mut request,
        api,
        key,
        "/auth/v1/token?grant_type=password",
        key,
        Some(json!({
            "email": actor_email,
            "password": password,
        })),
    )
    .await
    else {
        return false;
    };

    if signed_in
        .get("user")
        .and_then(|u| u.get("id"))
        .and_then(Value::as_str)
        != Some(actor_id)
    {
        return false;
    }
    let Some(fresh_token) = signed_in.get("access_token").and_then(Value::as_str) else {
        return false;
    };
    if fresh_token.is_empty() {
        return false;
    }

    let result = async {
        let Some(current) =
            auth_call(&mut request, api, key, "/auth/v1/user", fresh_token, None).await
        else {
            return false;
        };
        if current.get("id").and_then(Value::as_str) != Some(actor_id) {
            return false;
        }
        active_admin(&mut request, api, key, fresh_token, actor_id).await
    }
    .await;

    // Auth returns an empty response on logout. A failed cleanup cannot authorize deletion.
    let _ = request(AuthRequest {
        url: format!("{api}/auth/v1/logout?scope=local"),
        method: "POST",
        apikey: key,
        authorization: format!("Bearer {fresh_token}"),
        body: None,
        timeout: Duration::from_secs(5),
    })
    .await;

    result
}

/// Live reqwest-backed `authorize_reset` wrapper.
pub async fn authorize_reset_live(
    api: &str,
    key: &str,
    browser_token: &str,
    password: &str,
) -> Result<bool, String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("failed to build HTTP client: {e}"))?;

    Ok(authorize_reset(api, key, browser_token, password, |req| {
        let client = client.clone();
        let method = reqwest::Method::from_bytes(req.method.as_bytes()).map_err(|e| e.to_string());
        let url = req.url;
        let apikey = req.apikey.to_owned();
        let authorization = req.authorization;
        let body = req.body;
        let timeout = req.timeout;
        async move {
            let method = method?;
            let mut builder = client
                .request(method, &url)
                .timeout(timeout)
                .header("apikey", &apikey)
                .header("Authorization", &authorization)
                .header("Content-Type", "application/json");
            if let Some(body) = body {
                builder = builder.json(&body);
            }
            let resp = builder.send().await.map_err(|e| e.to_string())?;
            let status = resp.status().as_u16();
            let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
            let body: Value = if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?
            };
            Ok(AuthResponse { status, body })
        }
    })
    .await)
}

/// Executes the detached browser reset worker protocol (`running` -> reset -> `complete` / `failed`).
pub fn run_reset_worker(checkout: &Path, project: &str, receipt_id: &str) -> Result<(), String> {
    let runtime_dir = checkout.join(".local");
    private_directory(&runtime_dir)?;
    let receipt_path = runtime_dir.join("browser-reset.json");
    let write_state = |state: &str| {
        private_write(
            &receipt_path,
            &json!({
                "project": project,
                "id": receipt_id,
                "state": state,
            })
            .to_string(),
        )
    };
    write_state("running")?;
    match run_reset_with_confirm(checkout, project) {
        Ok(()) => {
            write_state("complete")?;
            Ok(())
        }
        Err(err) => {
            if let Err(state_err) = write_state("failed") {
                eprintln!("failed to write browser-reset failed state: {state_err}");
            }
            Err(err)
        }
    }
}

/// CLI entrypoint for `--admin-local-reset`.
pub async fn run_admin_local_reset(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage:\n  luminovia-ops --admin-local-reset status\n  luminovia-ops --admin-local-reset worker <project> <receipt_id>\n  luminovia-ops --admin-local-reset authorize <api> <apikey> <browser_token> <password>"
        );
        return ExitCode::SUCCESS;
    }

    let checkout = match std::env::current_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("cwd error: {e}");
            return ExitCode::FAILURE;
        }
    };

    let print_status = || match local_reset_target(&checkout) {
        Ok(config) => {
            let receipt_state = read_local_reset_receipt(&checkout, &config.id);
            println!(
                "{}",
                json!({
                    "project": config.id,
                    "receipt_state": receipt_state,
                })
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    };

    match args {
        [] => print_status(),
        [cmd] if cmd == "status" => print_status(),
        [cmd, project, receipt_id] if cmd == "worker" => {
            match run_reset_worker(&checkout, project, receipt_id) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::FAILURE
                }
            }
        }
        [cmd, api, key, browser_token, password] if cmd == "authorize" => {
            match authorize_reset_live(api, key, browser_token, password).await {
                Ok(true) => {
                    println!("{}", json!({ "authorized": true }));
                    ExitCode::SUCCESS
                }
                Ok(false) => {
                    println!("{}", json!({ "authorized": false }));
                    ExitCode::FAILURE
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("Invalid arguments for --admin-local-reset (try --help)");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    const ID: &str = "68fb716d-ffb4-4719-a81a-b332f3e35b08";
    const FACTOR: &str = "5f955a4f-a621-4265-a27e-638dd7885810";
    const ORIGIN: &str = "http://127.0.0.1:54321";
    const BROWSER: &str = "browser-token";

    struct FixtureOpts<'a> {
        role: &'a str,
        active: bool,
        totp: bool,
        revoked: bool,
    }

    impl Default for FixtureOpts<'_> {
        fn default() -> Self {
            Self {
                role: "admin",
                active: true,
                totp: false,
                revoked: false,
            }
        }
    }

    async fn run_auth_fixture(
        opts: FixtureOpts<'_>,
        password: &str,
    ) -> (bool, Vec<(String, String)>) {
        let calls: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
        let user = json!({
            "id": ID,
            "email": "admin@example.invalid",
            "email_confirmed_at": "2026-01-01",
            "factors": if opts.totp {
                json!([{ "id": FACTOR, "factor_type": "totp", "status": "verified" }])
            } else {
                json!([])
            },
        });

        let calls_ref = calls.clone();
        let role = opts.role.to_owned();
        let active = opts.active;
        let revoked = opts.revoked;

        let authorized = authorize_reset(ORIGIN, "publishable", BROWSER, password, move |req| {
            let path = req.url[ORIGIN.len()..].to_owned();
            let token = req.authorization.clone();
            let body = req.body.clone();
            let calls_inner = calls_ref.clone();
            let user_inner = user.clone();
            let role_inner = role.clone();

            async move {
                calls_inner.borrow_mut().push((path.clone(), token.clone()));
                if path == "/auth/v1/user" {
                    return Ok(AuthResponse {
                        status: 200,
                        body: user_inner,
                    });
                }
                if path.starts_with("/rest/v1/profiles?") {
                    return Ok(AuthResponse {
                        status: 200,
                        body: json!([{ "active": active }]),
                    });
                }
                if path.starts_with("/rest/v1/user_roles?") {
                    let effective_role = if revoked && token != format!("Bearer {BROWSER}") {
                        "management"
                    } else {
                        role_inner.as_str()
                    };
                    return Ok(AuthResponse {
                        status: 200,
                        body: json!([{ "role": effective_role }]),
                    });
                }
                if path == "/auth/v1/token?grant_type=password" {
                    let b = body.expect("password grant requires JSON body");
                    assert_eq!(b["email"], user_inner["email"]);
                    if b["password"] == "current password" {
                        return Ok(AuthResponse {
                            status: 200,
                            body: json!({
                                "user": user_inner,
                                "access_token": "fresh",
                            }),
                        });
                    }
                    return Ok(AuthResponse {
                        status: 400,
                        body: json!({}),
                    });
                }
                if path == "/auth/v1/logout?scope=local" {
                    return Ok(AuthResponse {
                        status: 204,
                        body: Value::Null,
                    });
                }
                panic!("Unexpected Auth request: {path}");
            }
        })
        .await;

        let recorded = calls.borrow().clone();
        (authorized, recorded)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn accepts_only_active_administrators_after_re_entering_their_password() {
        let (ok, _) = run_auth_fixture(FixtureOpts::default(), "current password").await;
        assert!(ok);

        for opts in [
            FixtureOpts {
                role: "management",
                ..Default::default()
            },
            FixtureOpts {
                role: "owner",
                ..Default::default()
            },
            FixtureOpts {
                active: false,
                ..Default::default()
            },
        ] {
            let (authorized, calls) = run_auth_fixture(opts, "current password").await;
            assert!(!authorized);
            assert!(
                !calls
                    .iter()
                    .any(|(path, _)| path.contains("grant_type=password"))
            );
        }

        let (wrong_pw, _) = run_auth_fixture(FixtureOpts::default(), "wrong").await;
        assert!(!wrong_pw);

        let (revoked_res, _) = run_auth_fixture(
            FixtureOpts {
                revoked: true,
                ..Default::default()
            },
            "current password",
        )
        .await;
        assert!(!revoked_res);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn legacy_account_factors_do_not_affect_current_password_only_verification() {
        let (authorized, calls) = run_auth_fixture(
            FixtureOpts {
                totp: true,
                ..Default::default()
            },
            "current password",
        )
        .await;
        assert!(authorized);
        assert_eq!(
            calls.last().map(|(_, token)| token.as_str()),
            Some("Bearer fresh")
        );
    }

    #[test]
    fn validates_reset_body_and_bearer_header() {
        assert_eq!(
            parse_reset_body(br#"{"confirmation":"DELETE","password":"secret"}"#),
            Some(ResetBody {
                confirmation: "DELETE".to_owned(),
                password: "secret".to_owned(),
            })
        );
        assert!(parse_reset_body(br#"{"confirmation":"NO","password":"secret"}"#).is_none());
        assert!(parse_reset_body(br#"{"confirmation":"DELETE","password":""}"#).is_none());
        assert_eq!(
            extract_bearer_token("Bearer abc.DEF-123_4"),
            Some("abc.DEF-123_4")
        );
        assert_eq!(extract_bearer_token("Bearer bad token"), None);
        assert!(is_loopback_remote_addr("127.0.0.1"));
        assert!(is_loopback_remote_addr("::1"));
        assert!(!is_loopback_remote_addr("10.0.0.1"));
    }
}
