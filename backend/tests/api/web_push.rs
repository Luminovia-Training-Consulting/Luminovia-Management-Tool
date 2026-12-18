//! Ported from `scripts/web-push-api-check.mjs`.
//! Actual disposable Auth/PostgREST + standard encryption; no provider network.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use aes_gcm::{Aes128Gcm, KeyInit, Nonce, aead::Aead};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use getrandom::{SysRng, rand_core::UnwrapErr};
use hkdf::Hkdf;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::elliptic_curve::Generate;
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, Sec1Point, SecretKey, ecdh::diffie_hellman};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{SupabaseClient, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

const RECORD_SIZE: u32 = 4096;

struct PushConfig {
    public_key: String,
    private_key: String,
    subject: String,
}

struct RequestDetails {
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

struct PushOutcome {
    outcome: &'static str,
    code: Option<String>,
    retry_after: Option<Value>,
}

#[derive(Default)]
struct PushCounts {
    accepted: usize,
    retry: usize,
    failed: usize,
    uncertain: usize,
    gone: usize,
    rpc_errors: usize,
}

fn generate_vapid_keys() -> (String, String) {
    let secret = SecretKey::generate_from_rng(&mut UnwrapErr(SysRng));
    let public_key = URL_SAFE_NO_PAD.encode(secret.public_key().to_sec1_point(false).as_bytes());
    let private_key = URL_SAFE_NO_PAD.encode(secret.to_bytes());
    (public_key, private_key)
}

fn get_vapid_headers(
    audience: &str,
    subject: &str,
    public_key: &str,
    private_key: &str,
) -> Result<BTreeMap<String, String>, QaError> {
    let private_bytes = URL_SAFE_NO_PAD
        .decode(private_key)
        .map_err(|e| QaError::new(format!("Invalid VAPID private key: {e}")))?;
    let signing = SigningKey::from_slice(&private_bytes)
        .map_err(|e| QaError::new(format!("Invalid VAPID P-256 signing key: {e}")))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| QaError::new(format!("System clock error: {e}")))?
        .as_secs();
    let header = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
    let claims = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json!({
        "aud": audience,
        "exp": now + 12 * 60 * 60,
        "sub": subject,
    }))?);
    let unsigned = format!("{header}.{claims}");
    let signature: Signature = signing.sign(unsigned.as_bytes());
    let token = format!(
        "{unsigned}.{}",
        URL_SAFE_NO_PAD.encode(signature.to_bytes())
    );
    let mut headers = BTreeMap::new();
    headers.insert(
        "Authorization".to_owned(),
        format!("vapid t={token}, k={public_key}"),
    );
    Ok(headers)
}

fn ece_encrypt_aes128gcm(
    payload: &[u8],
    user_public_key_b64: &str,
    user_auth_b64: &str,
) -> Result<Vec<u8>, QaError> {
    let ua_bytes = URL_SAFE_NO_PAD
        .decode(user_public_key_b64)
        .map_err(|e| QaError::new(format!("Invalid subscriber p256dh: {e}")))?;
    let auth_bytes = URL_SAFE_NO_PAD
        .decode(user_auth_b64)
        .map_err(|e| QaError::new(format!("Invalid subscriber auth: {e}")))?;
    let ua_point = Sec1Point::from_bytes(&ua_bytes)
        .map_err(|e| QaError::new(format!("Invalid subscriber point: {e}")))?;
    let ua_key = PublicKey::from_sec1_bytes(ua_point.as_bytes())
        .map_err(|e| QaError::new(format!("Invalid subscriber public key: {e}")))?;

    let sender = SecretKey::generate_from_rng(&mut UnwrapErr(SysRng));
    let as_public = sender.public_key().to_sec1_point(false);
    let shared = diffie_hellman(sender.to_nonzero_scalar(), ua_key.as_affine());

    let mut key_info = b"WebPush: info\x00".to_vec();
    key_info.extend_from_slice(&ua_bytes);
    key_info.extend_from_slice(as_public.as_bytes());
    let auth_hkdf = Hkdf::<Sha256>::new(Some(&auth_bytes), shared.raw_secret_bytes());
    let mut ikm = [0_u8; 32];
    auth_hkdf
        .expand(&key_info, &mut ikm)
        .map_err(|e| QaError::new(format!("HKDF ikm error: {e}")))?;

    let mut salt = [0_u8; 16];
    getrandom::fill(&mut salt).map_err(|e| QaError::new(format!("OS RNG error: {e}")))?;
    let content_hkdf = Hkdf::<Sha256>::new(Some(&salt), &ikm);
    let mut cek = [0_u8; 16];
    let mut nonce = [0_u8; 12];
    content_hkdf
        .expand(b"Content-Encoding: aes128gcm\x00", &mut cek)
        .map_err(|e| QaError::new(format!("HKDF cek error: {e}")))?;
    content_hkdf
        .expand(b"Content-Encoding: nonce\x00", &mut nonce)
        .map_err(|e| QaError::new(format!("HKDF nonce error: {e}")))?;

    let mut plaintext = Vec::with_capacity(payload.len() + 1);
    plaintext.extend_from_slice(payload);
    plaintext.push(2);
    let cipher = Aes128Gcm::new_from_slice(&cek)
        .map_err(|e| QaError::new(format!("AES-128-GCM key error: {e}")))?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), plaintext.as_slice())
        .map_err(|e| QaError::new(format!("AES-128-GCM encrypt error: {e}")))?;

    let mut body = Vec::with_capacity(21 + 65 + ciphertext.len());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(65);
    body.extend_from_slice(as_public.as_bytes());
    body.extend_from_slice(&ciphertext);
    Ok(body)
}

fn ece_decrypt_aes128gcm(
    body: &[u8],
    receiver_secret: &SecretKey,
    auth_secret: &[u8],
) -> Result<Vec<u8>, QaError> {
    if body.len() < 21 {
        return Err(QaError::new("Encrypted payload too short"));
    }
    let salt = &body[..16];
    let idlen = usize::from(body[20]);
    if idlen != 65 || body.len() < 21 + idlen {
        return Err(QaError::new("Invalid ECE sender key length"));
    }
    let as_pub_bytes = &body[21..21 + idlen];
    let ciphertext = &body[21 + idlen..];
    let sender_pub = PublicKey::from_sec1_bytes(as_pub_bytes)
        .map_err(|e| QaError::new(format!("Invalid sender public key: {e}")))?;
    let shared = diffie_hellman(receiver_secret.to_nonzero_scalar(), sender_pub.as_affine());

    let receiver_pub = receiver_secret.public_key().to_sec1_point(false);
    let mut key_info = b"WebPush: info\x00".to_vec();
    key_info.extend_from_slice(receiver_pub.as_bytes());
    key_info.extend_from_slice(as_pub_bytes);

    let mut ikm = [0_u8; 32];
    Hkdf::<Sha256>::new(Some(auth_secret), shared.raw_secret_bytes())
        .expand(&key_info, &mut ikm)
        .map_err(|e| QaError::new(format!("HKDF ikm error: {e}")))?;

    let content_hkdf = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut cek = [0_u8; 16];
    let mut nonce = [0_u8; 12];
    content_hkdf
        .expand(b"Content-Encoding: aes128gcm\x00", &mut cek)
        .map_err(|e| QaError::new(format!("HKDF cek error: {e}")))?;
    content_hkdf
        .expand(b"Content-Encoding: nonce\x00", &mut nonce)
        .map_err(|e| QaError::new(format!("HKDF nonce error: {e}")))?;

    let cipher = Aes128Gcm::new_from_slice(&cek)
        .map_err(|e| QaError::new(format!("AES-128-GCM key error: {e}")))?;
    let mut plaintext = cipher
        .decrypt(Nonce::from_slice(&nonce), ciphertext)
        .map_err(|e| QaError::new(format!("AES-128-GCM decrypt error: {e}")))?;
    while plaintext.last() == Some(&0) {
        plaintext.pop();
    }
    if plaintext.pop() != Some(2) {
        return Err(QaError::new("Missing RFC 8188 final record delimiter"));
    }
    Ok(plaintext)
}

fn request_details(config: &PushConfig, row: &Value) -> Result<RequestDetails, QaError> {
    let endpoint_str = row["subscription"]["endpoint"]
        .as_str()
        .ok_or_else(|| QaError::new("subscription.endpoint missing"))?;
    let endpoint = reqwest::Url::parse(endpoint_str)
        .map_err(|e| QaError::new(format!("Invalid subscription endpoint URL: {e}")))?;
    let payload = serde_json::to_vec(&json!({
        "id": row["id"],
        "token": row["device_token"],
        "locale": row["locale"],
    }))?;
    let p256dh = row["subscription"]["keys"]["p256dh"]
        .as_str()
        .ok_or_else(|| QaError::new("subscription.keys.p256dh missing"))?;
    let auth = row["subscription"]["keys"]["auth"]
        .as_str()
        .ok_or_else(|| QaError::new("subscription.keys.auth missing"))?;
    let body = ece_encrypt_aes128gcm(&payload, p256dh, auth)?;
    let headers = get_vapid_headers(
        &endpoint.origin().ascii_serialization(),
        &config.subject,
        &config.public_key,
        &config.private_key,
    )?;
    Ok(RequestDetails { headers, body })
}

async fn run<F>(
    service: &SupabaseClient,
    config: &PushConfig,
    mut send: F,
) -> Result<PushCounts, QaError>
where
    F: FnMut(&PushConfig, &Value) -> Result<PushOutcome, QaError>,
{
    let call = |name: &'static str, args: Value| {
        let client = service.clone();
        async move {
            let resp = client.rpc(name, args).await?;
            if let Some(err) = resp.error {
                return Err(QaError::new(format!(
                    "push_rpc_failed:{name}:{}: {}",
                    resp.status, err.message
                )));
            }
            Ok(resp.data.unwrap_or(Value::Null))
        }
    };

    let mut counts = PushCounts::default();
    call("refresh_push_reminders", json!({ "p_limit": 100 })).await?;
    let leases_val = call("lease_notification_push", json!({ "p_limit": 20 })).await?;
    let leases = leases_val
        .as_array()
        .ok_or_else(|| QaError::new("lease_notification_push must return a JSON array"))?;

    for lease in leases {
        let row = call(
            "prepare_notification_push",
            json!({
                "p_id": lease["id"],
                "p_lease_token": lease["lease_token"],
            }),
        )
        .await?;
        if row.is_null() {
            continue;
        }
        let outcome = send(config, &row)?;
        call(
            "finish_notification_push",
            json!({
                "p_id": lease["id"],
                "p_lease_token": lease["lease_token"],
                "p_outcome": outcome.outcome,
                "p_error_code": outcome.code,
                "p_retry_after": outcome.retry_after,
            }),
        )
        .await?;
        match outcome.outcome {
            "accepted" => counts.accepted += 1,
            "retry" => counts.retry += 1,
            "failed" => counts.failed += 1,
            "uncertain" => counts.uncertain += 1,
            "gone" => counts.gone += 1,
            _ => counts.rpc_errors += 1,
        }
    }
    Ok(counts)
}

#[tokio::test]
async fn api_web_push() {
    if !qa::require_portal_test_mode("api_web_push") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("push-owner", "lecturer").await?;
        let peer = fixture.actor("push-peer", "lecturer").await?;

        assert_eq!(
            fixture
                .sql("select count(*) from private.push_subscriptions where active")
                .await?,
            "0",
            "No unrelated active push device may enter a global worker fixture"
        );

        let previous: Value = serde_json::from_str(
            &fixture
                .sql("select to_jsonb(c) from private.push_configuration c")
                .await?,
        )?;

        let cleanup_fixture = Arc::clone(&fixture);
        let cleanup_service = fixture.service.clone();
        let owner_id = owner.id.clone();
        let peer_id = peer.id.clone();
        let prev_enabled = previous["enabled"]
            .as_bool()
            .ok_or_else(|| QaError::new("push_configuration.enabled missing"))?;
        let prev_public_key_sql = match previous.get("public_key").and_then(Value::as_str) {
            None => "null".to_owned(),
            Some(pk) => q(pk),
        };
        fixture.defer(async move {
            checked(
                cleanup_service
                    .from("notifications")
                    .delete()
                    .in_list("user_id", &[&owner_id, &peer_id])
                    .execute()
                    .await?,
                "Delete only own push notices/outbox",
            )?;
            cleanup_fixture
                .sql(&format!(
                    "update private.push_configuration set enabled={prev_enabled},public_key={prev_public_key_sql} where singleton=true"
                ))
                .await?;
            Ok(())
        });

        let (vapid_public, vapid_private) = generate_vapid_keys();
        checked(
            fixture
                .service
                .rpc(
                    "configure_web_push",
                    json!({
                        "p_public_key": vapid_public,
                        "p_enabled": true,
                    }),
                )
                .await?,
            "Configure disposable public push key",
        )?;

        let configured = checked(
            owner.client.rpc_empty("my_push_devices").await?,
            "my_push_devices",
        )?;
        assert_eq!(configured["enabled"], json!(true));
        assert_eq!(configured["public_key"], json!(vapid_public));
        assert_eq!(
            owner
                .client
                .rpc(
                    "configure_web_push",
                    json!({
                        "p_public_key": vapid_public,
                        "p_enabled": true,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let curve = SecretKey::generate_from_rng(&mut UnwrapErr(SysRng));
        let mut auth_raw = [0_u8; 16];
        getrandom::fill(&mut auth_raw).map_err(|e| QaError::new(format!("OS RNG error: {e}")))?;
        let auth = URL_SAFE_NO_PAD.encode(auth_raw);
        let device_token = random_uuid();
        let subscription = json!({
            "endpoint": "https://fcm.googleapis.com/fcm/send/fictional-api-token",
            "keys": {
                "p256dh": URL_SAFE_NO_PAD.encode(curve.public_key().to_sec1_point(false).as_bytes()),
                "auth": auth,
            },
        });

        let device = checked(
            owner
                .client
                .rpc(
                    "register_push_device",
                    json!({
                        "p_subscription": subscription,
                        "p_device_token": device_token,
                        "p_label": "Fictional browser",
                    }),
                )
                .await?,
            "Register own real Auth push device",
        )?;

        let owner_devices = checked(
            owner.client.rpc_empty("my_push_devices").await?,
            "owner my_push_devices",
        )?;
        assert_eq!(owner_devices["devices"][0]["id"], device);
        assert_eq!(
            checked(
                peer.client.rpc_empty("my_push_devices").await?,
                "peer my_push_devices",
            )?["devices"],
            json!([])
        );
        assert_eq!(
            peer.client
                .rpc(
                    "register_push_device",
                    json!({
                        "p_subscription": subscription,
                        "p_device_token": random_uuid(),
                        "p_label": "Forged",
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            owner
                .client
                .rpc("lease_notification_push", json!({ "p_limit": 1 }))
                .await?
                .error_code(),
            Some("42501")
        );

        let notice = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": notice,
                    "user_id": owner.id,
                    "kind": "claim_cancelled",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Commit scoped push notification",
        )?;

        let mut sent = 0_usize;
        let config = PushConfig {
            public_key: vapid_public,
            private_key: vapid_private,
            subject: "mailto:info@example.invalid".to_owned(),
        };
        let result = run(&fixture.service, &config, |cfg, row| {
            sent += 1;
            let details = request_details(cfg, row)?;
            assert!(
                details
                    .headers
                    .get("Authorization")
                    .is_some_and(|h| h.starts_with("vapid t="))
            );
            let plaintext = ece_decrypt_aes128gcm(&details.body, &curve, &auth_raw)?;
            let message: Value = serde_json::from_slice(&plaintext)?;
            assert_eq!(message["token"], json!(device_token));
            assert_eq!(message["locale"], json!("en"));
            let mut keys: Vec<&str> = message
                .as_object()
                .ok_or_else(|| QaError::new("Decrypted message must be a JSON object"))?
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort_unstable();
            assert_eq!(keys, vec!["id", "locale", "token"]);
            Ok(PushOutcome {
                outcome: "accepted",
                code: None,
                retry_after: None,
            })
        })
        .await?;

        assert_eq!(sent, 1);
        assert_eq!(result.accepted, 1);
        assert_eq!(result.rpc_errors, 0);
        assert_eq!(
            fixture
                .sql(&format!(
                    "select state from private.notification_push_outbox where notification_id={}",
                    q(&notice)
                ))
                .await?,
            "accepted"
        );

        checked(
            owner
                .client
                .rpc("remove_push_device", json!({ "p_device_id": device }))
                .await?,
            "Remove own push consent",
        )?;
        assert_eq!(
            checked(
                owner.client.rpc_empty("my_push_devices").await?,
                "owner my_push_devices after removal",
            )?["devices"],
            json!([])
        );

        println!(
            "PASS actual Auth/REST push consent/foreign isolation/worker denial, committed outbox through real worker/standard encryption, accepted completion and device removal; no provider network"
        );
        Ok(())
    })
    .await
    .expect("api_web_push failed");
}
