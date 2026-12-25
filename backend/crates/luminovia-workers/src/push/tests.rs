use super::{
    crypto,
    network::Outcome,
    runtime::{Counts, Queue, deliver_with_stop, prepare},
    vapid::Vapid,
};

async fn deliver(
    queue: &mut impl Queue,
    leases: Vec<Lease>,
    deadline: Instant,
    send: impl AsyncFnMut(&Value) -> Outcome,
) -> Counts {
    deliver_with_stop(queue, leases, deadline, || false, send).await
}
use aes_gcm::{Aes128Gcm, KeyInit, Nonce, aead::Aead};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use hkdf::Hkdf;
use luminovia_db::invoice_repository::mail_worker::Lease;
use p256::{
    PublicKey, SecretKey,
    ecdh::diffie_hellman,
    ecdsa::{Signature, VerifyingKey, signature::Verifier},
    elliptic_curve::sec1::ToSec1Point,
};
use serde_json::{Value, json};
use sha2::Sha256;
use std::time::Duration;
use tokio::time::Instant;

fn key(bytes: u8) -> (SecretKey, String) {
    let secret = SecretKey::from_slice(&[bytes; 32]).unwrap();
    let public = B64.encode(secret.public_key().to_sec1_point(false));
    (secret, public)
}

#[test]
fn subscriber_decrypts_only_binding_and_verifies_provider_scoped_vapid() {
    let (signer, app) = key(1);
    let (client, subscriber) = key(2);
    let subject = "mailto:push@example.org";
    let secret = B64.encode(signer.to_bytes());
    assert!(Vapid::new(&subscriber, &secret, subject).is_err());
    let vapid = Vapid::new(&app, &secret, subject).unwrap();
    let auth = [9; 16];
    let row = json!({
        "id":"a1111111-1111-4111-8111-111111111111",
        "device_token":"b2222222-2222-4222-8222-222222222222",
        "locale":"de","title":"private","lease_token":"private",
        "subscription":{"endpoint":"https://fcm.googleapis.com/push/token",
            "keys":{"p256dh":subscriber,"auth":B64.encode(auth)}}
    });
    let (_, authorization, body) = prepare(&row, &vapid).unwrap();
    let token = authorization
        .strip_prefix("vapid t=")
        .unwrap()
        .strip_suffix(&format!(", k={app}"))
        .unwrap();
    let (unsigned, signature) = token.rsplit_once('.').unwrap();
    let signature = Signature::from_slice(&B64.decode(signature).unwrap()).unwrap();
    VerifyingKey::from(signer.public_key())
        .verify(unsigned.as_bytes(), &signature)
        .unwrap();
    let (header, claims) = unsigned.split_once('.').unwrap();
    let decode = |s: &str| serde_json::from_slice::<Value>(&B64.decode(s).unwrap()).unwrap();
    assert_eq!(decode(header), json!({"typ":"JWT","alg":"ES256"}));
    let claims = decode(claims);
    assert_eq!(claims["aud"], "https://fcm.googleapis.com");
    assert_eq!(claims["sub"], subject);

    // Independent receiver-side derivation using the transmitted salt and public key.
    assert_eq!(body[16..20], 4096u32.to_be_bytes());
    assert_eq!(body[20], 65);
    let sender = PublicKey::from_sec1_bytes(&body[21..86]).unwrap();
    let shared = diffie_hellman(client.to_nonzero_scalar(), sender.as_affine());
    let info = [
        b"WebPush: info\0".as_slice(),
        client.public_key().to_sec1_point(false).as_bytes(),
        &body[21..86],
    ]
    .concat();
    let mut ikm = [0; 32];
    Hkdf::<Sha256>::new(Some(&auth), shared.raw_secret_bytes())
        .expand(&info, &mut ikm)
        .unwrap();
    let hk = Hkdf::<Sha256>::new(Some(&body[..16]), &ikm);
    let mut cek = [0; 16];
    let mut nonce = [0; 12];
    hk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .unwrap();
    hk.expand(b"Content-Encoding: nonce\0", &mut nonce).unwrap();
    let cipher = Aes128Gcm::new_from_slice(&cek).unwrap();
    let mut payload = cipher.decrypt(&Nonce::from(nonce), &body[86..]).unwrap();
    assert_eq!(payload.pop(), Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&payload).unwrap(),
        json!({"id":row["id"],"token":row["device_token"],"locale":"de"})
    );
    let mut tampered = body[86..].to_vec();
    tampered[0] ^= 1;
    assert!(
        cipher
            .decrypt(&Nonce::from(nonce), tampered.as_slice())
            .is_err()
    );
}

#[test]
fn encryption_respects_single_record_limit_and_validates_keys() {
    let (_, public) = key(3);
    let auth = B64.encode([7; 16]);
    assert_eq!(
        crypto::encrypt(&public, &auth, &[0; 3993]).unwrap().len(),
        4096
    );
    assert!(crypto::encrypt(&public, &auth, &[0; 3994]).is_err());
    assert!(crypto::encrypt(&public, &auth, &[]).is_err());
    assert!(crypto::encrypt(&public, "invalid", b"x").is_err());
    assert!(crypto::encrypt(&B64.encode([0; 65]), &auth, b"x").is_err());
}

#[derive(Default)]
struct Fixture {
    prepared: usize,
    row: Option<Value>,
    finished: Vec<Outcome>,
}
impl Queue for Fixture {
    async fn prepare(&mut self, _: &Lease) -> Result<Option<Value>, ()> {
        self.prepared += 1;
        Ok(self.row.take())
    }
    async fn finish(&mut self, _: &Lease, result: Outcome) -> bool {
        self.finished.push(result);
        false
    }
}
fn lease() -> Lease {
    Lease {
        id: "a1111111-1111-4111-8111-111111111111".into(),
        lease_token: "b2222222-2222-4222-8222-222222222222".into(),
    }
}

#[tokio::test]
async fn no_resend_after_accepted_push_even_if_completion_fails() {
    let item = lease();
    let mut queue = Fixture {
        row: Some(json!({"id":item.id,"lease_token":item.lease_token})),
        ..Default::default()
    };
    let mut sends = 0;
    let counts = deliver(
        &mut queue,
        vec![item],
        Instant::now() + Duration::from_secs(5),
        async |_| {
            sends += 1;
            ("accepted", None, None)
        },
    )
    .await;
    assert_eq!(
        (counts.accepted, counts.rpc_errors, sends, queue.prepared),
        (1, 1, 1, 1)
    );
    assert_eq!(queue.finished, [("accepted", None, None)]);
}

#[tokio::test]
async fn expired_batches_suppressed_rows_and_mismatched_leases_do_not_send() {
    let mut queue = Fixture::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    let expired = deliver(
        &mut queue,
        vec![lease()],
        Instant::now(),
        async |_| panic!(),
    )
    .await;
    assert_eq!((expired.rpc_errors, queue.prepared), (1, 0));
    let suppressed = deliver(&mut queue, vec![lease()], deadline, async |_| panic!()).await;
    assert_eq!(suppressed.suppressed, 1);
    assert!(queue.finished.is_empty());
    for field in ["id", "lease_token"] {
        let item = lease();
        let mut row = json!({"id":item.id,"lease_token":item.lease_token});
        row[field] = json!("unrelated");
        queue.row = Some(row);
        let counts = deliver(&mut queue, vec![item], deadline, async |_| panic!()).await;
        assert_eq!(counts.failed, 1);
        assert_eq!(
            queue.finished.pop(),
            Some(("failed", Some("lease_payload_invalid"), None))
        );
    }
}

#[tokio::test]
async fn push_drain_caps_at_three_full_rounds_and_stops_on_partial_or_rpc_error() {
    use super::runtime::{Counts, drain_rounds};

    for (ready, expected) in [(0, 1), (19, 1), (20, 2), (39, 2), (60, 3), (120, 3)] {
        let mut rounds = 0;
        let mut remaining = ready;
        drain_rounds(
            || false,
            async || {
                rounds += 1;
                let accepted = remaining.min(20);
                remaining -= accepted;
                Ok(Counts {
                    accepted,
                    ..Default::default()
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(rounds, expected, "ready={ready}");
    }

    let mut rounds = 0;
    drain_rounds(
        || false,
        async || {
            rounds += 1;
            Ok(Counts {
                accepted: 20,
                rpc_errors: 1,
                ..Default::default()
            })
        },
    )
    .await
    .unwrap();
    assert_eq!(rounds, 1);

    let stopped = std::cell::Cell::new(false);
    let mut rounds = 0;
    drain_rounds(
        || stopped.get(),
        async || {
            stopped.set(true);
            rounds += 1;
            Ok(Counts {
                accepted: 20,
                ..Default::default()
            })
        },
    )
    .await
    .unwrap();
    assert_eq!(rounds, 1);
}

#[tokio::test]
async fn deliver_with_stop_halts_before_preparing_remaining_leases() {
    use super::runtime::deliver_with_stop;
    use std::cell::Cell;

    let first = lease();
    let second = Lease {
        id: "c3333333-3333-4333-8333-333333333333".into(),
        lease_token: "d4444444-4444-4444-8444-444444444444".into(),
    };
    let mut queue = Fixture {
        row: Some(json!({"id": first.id, "lease_token": first.lease_token})),
        ..Default::default()
    };
    let stopped = Cell::new(false);
    let mut sends = 0;
    let counts = deliver_with_stop(
        &mut queue,
        vec![first, second],
        Instant::now() + Duration::from_secs(5),
        || stopped.get(),
        async |_| {
            sends += 1;
            stopped.set(true);
            ("accepted", None, None)
        },
    )
    .await;
    assert_eq!(counts.accepted, 1);
    assert_eq!(sends, 1);
    assert_eq!(queue.prepared, 1);
}
