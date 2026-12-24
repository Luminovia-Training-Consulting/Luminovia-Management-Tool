//! Ported from `scripts/username-auth-api-check.mjs`.
//! Verify the credential exchange against native Auth in the disposable stack.

use std::collections::HashSet;
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Method;
use reqwest::header::{CACHE_CONTROL, LOCATION, ORIGIN};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::time::sleep;
use url::Url;

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{SupabaseClient, with_api_fixture};
use crate::qa::util::{load_env_file, random_uuid, test_workspace_root};

struct DeviceSession {
    client: SupabaseClient,
    refresh_token: String,
}

fn env_or_test_local(key: &str) -> Option<String> {
    if let Ok(val) = std::env::var(key)
        && !val.is_empty()
    {
        return Some(val);
    }
    let env_path = test_workspace_root().join(".env.test.local");
    if env_path.is_file()
        && let Ok(map) = load_env_file(&env_path)
    {
        return map.get(key).filter(|v| !v.is_empty()).cloned();
    }
    None
}

fn build_http_client(follow_redirects: bool) -> Result<reqwest::Client, QaError> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(30));
    if !follow_redirects {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }
    if let Some(cert_path) = std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty()) {
        let pem = std::fs::read(std::path::Path::new(&cert_path))?;
        let cert = reqwest::Certificate::from_pem(&pem)?;
        builder = builder.add_root_certificate(cert);
    }
    Ok(builder.build()?)
}

async fn sign_in(
    http: &reqwest::Client,
    base_url: &str,
    anon_key: &str,
    identifier: &str,
    password: &str,
) -> Result<(u16, String, Value), QaError> {
    let endpoint = Url::parse(&format!("{}/", base_url.trim_end_matches('/')))
        .map_err(|e| QaError::new(format!("Invalid base URL: {e}")))?
        .join("functions/v1/human-login")
        .map_err(|e| QaError::new(format!("Invalid human-login URL: {e}")))?;
    let resp = http
        .post(endpoint)
        .header("apikey", anon_key)
        .json(&json!({ "identifier": identifier, "password": password }))
        .send()
        .await?;
    let status = resp.status().as_u16();
    let cache_control = resp
        .headers()
        .get(CACHE_CONTROL)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let body: Value = resp.json().await?;
    Ok((status, cache_control, body))
}

async fn refresh_token_raw(
    http: &reqwest::Client,
    base_url: &str,
    anon_key: &str,
    refresh_token: &str,
) -> Result<(u16, Value), QaError> {
    let endpoint = Url::parse(&format!("{}/", base_url.trim_end_matches('/')))
        .map_err(|e| QaError::new(format!("Invalid base URL: {e}")))?
        .join("auth/v1/token?grant_type=refresh_token")
        .map_err(|e| QaError::new(format!("Invalid refresh URL: {e}")))?;
    let resp = http
        .post(endpoint)
        .header("apikey", anon_key)
        .json(&json!({ "refresh_token": refresh_token }))
        .send()
        .await?;
    let status = resp.status().as_u16();
    let body: Value = resp.json().await?;
    Ok((status, body))
}

async fn refresh_device(
    http: &reqwest::Client,
    base_url: &str,
    anon_key: &str,
    expected_user_id: &str,
    device: &mut DeviceSession,
) -> Result<String, QaError> {
    let (status, body) = refresh_token_raw(http, base_url, anon_key, &device.refresh_token).await?;
    if !(200..300).contains(&status) {
        return Err(QaError::http(
            status,
            None,
            format!("Refresh session failed ({status}): {body}"),
        ));
    }
    assert_eq!(
        body["user"]["id"].as_str(),
        Some(expected_user_id),
        "This device can refresh its session"
    );
    let access_token = body["access_token"]
        .as_str()
        .ok_or_else(|| QaError::new("Refresh response missing access_token"))?;
    let new_refresh = body["refresh_token"]
        .as_str()
        .ok_or_else(|| QaError::new("Refresh response missing refresh_token"))?
        .to_owned();
    device.client.set_access_token(access_token);
    device.refresh_token = new_refresh.clone();
    Ok(new_refresh)
}

fn decode_jwt_claims(jwt: &str) -> Result<Value, QaError> {
    let payload_b64 = jwt
        .split('.')
        .nth(1)
        .ok_or_else(|| QaError::new("Invalid JWT format"))?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|e| QaError::new(format!("Invalid JWT base64url: {e}")))?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn extract_first_href(html: &str) -> Option<String> {
    let marker = "href=\"";
    let start = html.find(marker)? + marker.len();
    let end = html[start..].find('"')?;
    let raw = &html[start..start + end];
    if raw.is_empty() {
        return None;
    }
    Some(raw.replace("&amp;", "&"))
}

#[tokio::test]
async fn api_username_auth() {
    if !qa::require_portal_test_mode("api_username_auth") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let user = fixture.actor("email-login", "lecturer").await?;
        let alias = format!("course-{}", &random_uuid()[..8]);
        let key = fixture.anon_key.clone();
        let password = env_or_test_local("E2E_PASSWORD")
            .ok_or_else(|| QaError::new("Disposable account password required"))?;
        let http = build_http_client(true)?;
        let no_redirect_http = build_http_client(false)?;

        let upper_email = user.email.to_uppercase();
        let (r1, r2, r3) = tokio::try_join!(
            sign_in(&http, &fixture.url, &key, &user.email, &password),
            sign_in(&http, &fixture.url, &key, &upper_email, &password),
            sign_in(&http, &fixture.url, &key, &user.email, &password),
        )?;

        let mut sessions: Vec<DeviceSession> = Vec::with_capacity(3);
        let mut session_ids = HashSet::new();

        for (status, cache_control, session) in [r1, r2, r3] {
            assert_eq!(status, 200, "Human login must establish an Auth session");
            assert!(
                cache_control.to_ascii_lowercase().contains("no-store"),
                "Expected Cache-Control no-store, got {cache_control:?}"
            );
            let access_token = session["access_token"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| QaError::new("Session missing non-empty access_token"))?
                .to_owned();
            let refresh_token = session["refresh_token"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| QaError::new("Session missing non-empty refresh_token"))?
                .to_owned();

            let client = SupabaseClient::new(&fixture.url, &key)?;
            client.set_access_token(&access_token);
            let user_resp = client.get_user().await?;
            assert!(
                user_resp.error.is_none(),
                "Native Auth must accept the issued token: {:?}",
                user_resp.error
            );
            assert_eq!(
                user_resp.data.as_ref().and_then(|u| u["id"].as_str()),
                Some(user.id.as_str()),
                "Email login must reach the original Auth identity"
            );

            let claims = decode_jwt_claims(&access_token)?;
            let session_id = claims["session_id"]
                .as_str()
                .ok_or_else(|| QaError::new("JWT claims missing session_id"))?;
            assert!(
                session_id.len() == 36
                    && session_id
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() || b == b'-'),
                "session_id must look like a UUID, got {session_id}"
            );
            session_ids.insert(session_id.to_owned());

            let retired = client.rpc_empty("account_username").await?;
            assert!(
                retired.error.is_some(),
                "The old alias endpoint must be inaccessible"
            );

            sessions.push(DeviceSession {
                client,
                refresh_token,
            });
        }

        assert_eq!(
            session_ids.len(),
            3,
            "Concurrent password exchanges create independent sessions"
        );

        let mut iter = sessions.into_iter();
        let mut first = iter.next().expect("session 0");
        let mut second = iter.next().expect("session 1");
        let mut third = iter.next().expect("session 2");

        tokio::try_join!(
            refresh_device(&http, &fixture.url, &key, &user.id, &mut first),
            refresh_device(&http, &fixture.url, &key, &user.id, &mut second),
            refresh_device(&http, &fixture.url, &key, &user.id, &mut third),
        )?;

        let revoked = refresh_device(&http, &fixture.url, &key, &user.id, &mut first).await?;
        let logout_resp = first
            .client
            .request_json(
                Method::POST,
                "/auth/v1/logout?scope=local",
                None,
                None,
                None,
            )
            .await?;
        assert!(
            logout_resp.error.is_none(),
            "Local signOut must succeed: {:?}",
            logout_resp.error
        );

        let (rejected_status, _) = refresh_token_raw(&http, &fixture.url, &key, &revoked).await?;
        assert!(
            !(200..300).contains(&rejected_status),
            "The signed-out device's token can no longer refresh"
        );

        tokio::try_join!(
            refresh_device(&http, &fixture.url, &key, &user.id, &mut second),
            refresh_device(&http, &fixture.url, &key, &user.id, &mut third),
        )?;
        println!(
            "PASS three concurrent native sessions refresh independently after device-only sign-out"
        );

        assert_eq!(
            sign_in(&http, &fixture.url, &key, &alias, &password)
                .await?
                .0,
            401
        );
        let missing_alias = format!("missing-{}", &random_uuid()[..8]);
        for identifier in [alias, missing_alias] {
            let (status, _, body) = sign_in(
                &http,
                &fixture.url,
                &key,
                &identifier,
                "FictionalWrongPassword42!",
            )
            .await?;
            assert_eq!(status, 401);
            assert_eq!(body["error"], "invalid_credentials");
            assert_eq!(body["status"], 401);
            assert!(
                body["detail"].as_str().is_some_and(|d| !d.is_empty()),
                "expected non-empty RFC 9457 detail in {body}"
            );
            assert!(
                body["type"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("urn:luminovia:problem:")),
                "expected RFC 9457 problem type in {body}"
            );
        }

        let origin = env_or_test_local("PORTAL_APP_ORIGIN")
            .unwrap_or_else(|| fixture.recovery_endpoints.app_origin.clone());
        let mailpit_raw = env_or_test_local("E2E_MAILPIT_URL")
            .unwrap_or_else(|| fixture.recovery_endpoints.mailpit_origin.clone());
        let mailpit = Url::parse(&mailpit_raw)
            .map_err(|e| QaError::new(format!("Invalid mailpit URL: {e}")))?;
        let expected_mailpit = Url::parse(&fixture.recovery_endpoints.mailpit_origin)
            .map_err(|e| QaError::new(format!("Invalid expected mailpit URL: {e}")))?;
        assert_eq!(origin, fixture.recovery_endpoints.app_origin);
        assert_eq!(mailpit.as_str(), expected_mailpit.as_str());

        let mut verifier_bytes = [0_u8; 42];
        getrandom::fill(&mut verifier_bytes)
            .map_err(|e| QaError::new(format!("CSPRNG error: {e}")))?;
        let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

        let mut recover_url = Url::parse(&format!("{}/", fixture.url.trim_end_matches('/')))
            .map_err(|e| QaError::new(format!("Invalid base URL: {e}")))?
            .join("auth/v1/recover")
            .map_err(|e| QaError::new(format!("Invalid recover URL: {e}")))?;
        recover_url
            .query_pairs_mut()
            .append_pair("redirect_to", &format!("{origin}/auth/callback"));

        let submitted = http
            .post(recover_url)
            .header("apikey", &key)
            .header(ORIGIN, &origin)
            .json(&json!({
                "email": user.email,
                "code_challenge": challenge,
                "code_challenge_method": "s256",
            }))
            .send()
            .await?;
        assert_eq!(submitted.status().as_u16(), 200);

        let messages_url = mailpit
            .join("/api/v1/messages")
            .map_err(|e| QaError::new(format!("Invalid Mailpit messages URL: {e}")))?;
        let mut captured: Option<Value> = None;
        for _ in 0..40 {
            let response = http.get(messages_url.clone()).send().await?;
            assert_eq!(response.status().as_u16(), 200);
            let inbox: Value = response.json().await?;
            captured = inbox["messages"].as_array().and_then(|msgs| {
                msgs.iter()
                    .find(|msg| {
                        msg["To"].as_array().is_some_and(|tos| {
                            tos.iter()
                                .any(|r| r["Address"].as_str() == Some(user.email.as_str()))
                        })
                    })
                    .cloned()
            });
            if captured.is_some() {
                break;
            }
            sleep(Duration::from_millis(200)).await;
        }
        let captured = captured.ok_or_else(|| {
            QaError::new("The fictional account receives a recovery email in Mailpit")
        })?;
        let captured_id = captured["ID"]
            .as_str()
            .ok_or_else(|| QaError::new("Captured Mailpit message missing ID"))?;
        let message_url = mailpit
            .join(&format!("/api/v1/message/{captured_id}"))
            .map_err(|e| QaError::new(format!("Invalid Mailpit message URL: {e}")))?;
        let message: Value = http.get(message_url).send().await?.json().await?;
        let html = message["HTML"]
            .as_str()
            .ok_or_else(|| QaError::new("Captured Mailpit message missing HTML"))?;
        let href = extract_first_href(html)
            .ok_or_else(|| QaError::new("The captured message includes the recovery link"))?;

        let confirmation = Url::parse(&href)
            .map_err(|e| QaError::new(format!("Invalid confirmation link: {e}")))?;
        let expected_confirm = Url::parse(&fixture.recovery_endpoints.confirmation_url)
            .map_err(|e| QaError::new(format!("Invalid expected confirmation URL: {e}")))?;
        assert_eq!(confirmation.origin(), expected_confirm.origin());
        assert_eq!(confirmation.path(), expected_confirm.path());
        assert_eq!(confirmation.username(), "");
        assert_eq!(confirmation.password(), None);

        let verified = no_redirect_http.get(confirmation).send().await?;
        let location = verified
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        let origin_url =
            Url::parse(&origin).map_err(|e| QaError::new(format!("Invalid origin URL: {e}")))?;
        let callback = origin_url
            .join(location)
            .map_err(|e| QaError::new(format!("Invalid redirect callback URL: {e}")))?;
        assert_eq!(callback.origin(), origin_url.origin());
        assert_eq!(callback.path(), "/auth/callback");
        let code = callback
            .query_pairs()
            .find(|(k, _)| k == "code")
            .map(|(_, v)| v.into_owned())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                QaError::new("Native Auth returns a one-time PKCE authorization code")
            })?;

        let token_url = Url::parse(&format!("{}/", fixture.url.trim_end_matches('/')))
            .map_err(|e| QaError::new(format!("Invalid base URL: {e}")))?
            .join("auth/v1/token?grant_type=pkce")
            .map_err(|e| QaError::new(format!("Invalid PKCE token URL: {e}")))?;
        let exchange = http
            .post(token_url)
            .header("apikey", &key)
            .json(&json!({
                "auth_code": code,
                "code_verifier": verifier,
            }))
            .send()
            .await?;
        assert_eq!(exchange.status().as_u16(), 200);
        let recovery: Value = exchange.json().await?;
        assert_eq!(recovery["user"]["id"].as_str(), Some(user.id.as_str()));
        println!(
            "PASS one-time email recovery through native Auth, PKCE and fictional Mailpit delivery"
        );
        println!(
            "PASS native Auth accepts email and rejects username sign-in and invalid credentials"
        );
        Ok(())
    })
    .await
    .expect("api_username_auth failed");
}
