//! Private, single-operation client for the authenticated entry worker stream.
use std::{
    collections::HashMap,
    io::{self, Write},
    num::NonZeroU32,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use hmac::{Hmac, KeyInit, Mac};
use serde::Serialize;
use serde_json::Value;
use sha2::Sha256;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::timeout,
};
use zeroize::Zeroizing;

use luminovia_db::website_enquiry_http::{ReceiveError, ReceiveResult};
use luminovia_domain::hex::is_hex_key64;

const FAMILY: &[u8] = b"entry";
const OPERATION: &[u8] = b"receive_website_enquiry";
const MAX_REQUEST: usize = 4 * 1024 * 1024;
const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const TAG_LEN: usize = 32;
const DEADLINE: Duration = Duration::from_secs(13);
const CONFLICT: &str = "Website enquiry retry conflict";
const DEFAULT_ENQUIRY_PER_MIN: u32 = 60;
const MAX_RATE_LIMIT_BUCKETS: usize = 1024;
const WINDOW_NS: u128 = 60_000_000_000;

struct TokenBucket {
    tokens_scaled: u128,
    last_refill: Instant,
}

struct SenderRateLimiter {
    enabled: bool,
    rate_per_min: u128,
    capacity_scaled: u128,
    full_refill: Duration,
    buckets: Mutex<HashMap<String, TokenBucket>>,
}

fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(val) => match val.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

fn parse_rate_limit_env(name: &str, default: u32) -> NonZeroU32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .and_then(NonZeroU32::new)
        .or_else(|| NonZeroU32::new(default))
        .unwrap_or(NonZeroU32::MIN)
}

fn parse_optional_burst_env(name: &str) -> Option<NonZeroU32> {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .and_then(NonZeroU32::new)
}

impl SenderRateLimiter {
    fn from_env() -> Self {
        let per_min =
            parse_rate_limit_env("PORTAL_RATE_LIMIT_ENQUIRY_PER_MIN", DEFAULT_ENQUIRY_PER_MIN);
        let burst = parse_optional_burst_env("PORTAL_RATE_LIMIT_ENQUIRY_BURST").unwrap_or(per_min);
        Self::new(env_flag("PORTAL_RATE_LIMIT_ENABLED", true), per_min, burst)
    }

    fn new(enabled: bool, per_min: NonZeroU32, burst: NonZeroU32) -> Self {
        let rate_per_min = u128::from(per_min.get());
        let capacity = u128::from(burst.get());
        let full_ns = capacity
            .saturating_mul(WINDOW_NS)
            .div_ceil(rate_per_min)
            .min(u128::from(u64::MAX));
        Self {
            enabled,
            rate_per_min,
            capacity_scaled: capacity.saturating_mul(WINDOW_NS),
            full_refill: Duration::from_nanos(full_ns as u64),
            buckets: Mutex::new(HashMap::new()),
        }
    }

    fn check(&self, key: &str, now: Instant) -> Result<(), u64> {
        if !self.enabled {
            return Ok(());
        }
        let mut map = match self.buckets.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if !map.contains_key(key) && map.len() >= MAX_RATE_LIMIT_BUCKETS {
            map.retain(|_, bucket| {
                now.saturating_duration_since(bucket.last_refill) < self.full_refill
            });
            if map.len() >= MAX_RATE_LIMIT_BUCKETS
                && let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, bucket)| bucket.last_refill)
                    .map(|(sender, _)| sender.clone())
            {
                map.remove(&oldest);
            }
        }
        let bucket = map.entry(key.to_owned()).or_insert(TokenBucket {
            tokens_scaled: self.capacity_scaled,
            last_refill: now,
        });
        let elapsed_ns = now.saturating_duration_since(bucket.last_refill).as_nanos();
        if elapsed_ns > 0 {
            let added = elapsed_ns.saturating_mul(self.rate_per_min);
            bucket.tokens_scaled = bucket
                .tokens_scaled
                .saturating_add(added)
                .min(self.capacity_scaled);
            bucket.last_refill = now;
        }
        if bucket.tokens_scaled >= WINDOW_NS {
            bucket.tokens_scaled -= WINDOW_NS;
            return Ok(());
        }
        let deficit = WINDOW_NS - bucket.tokens_scaled;
        let wait_ns = deficit.div_ceil(self.rate_per_min);
        let retry_after = wait_ns.div_ceil(1_000_000_000).max(1);
        Err(u64::try_from(retry_after).unwrap_or(u64::MAX))
    }
}

#[cfg(target_os = "linux")]
fn global_sender_limiter() -> &'static SenderRateLimiter {
    static LIMITER: OnceLock<SenderRateLimiter> = OnceLock::new();
    LIMITER.get_or_init(SenderRateLimiter::from_env)
}

#[derive(Serialize)]
struct EnquiryArgs<'a> {
    p_sender_hash: &'a str,
    p_submission_id: &'a str,
    p_payload: &'a Value,
}

struct BoundedRequest {
    bytes: Zeroizing<Vec<u8>>,
    exceeded: bool,
}

impl Write for BoundedRequest {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.bytes.len().saturating_add(bytes.len()) > MAX_REQUEST {
            self.exceeded = true;
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn unavailable() -> ReceiveResult {
    ReceiveResult {
        data: None,
        error: Some(ReceiveError {
            code: Some("08006".into()),
            message: Some("Service unavailable".into()),
        }),
    }
}
fn coded(code: &str) -> ReceiveResult {
    let message = if code == "40001" {
        CONFLICT
    } else {
        "Request declined"
    };
    ReceiveResult {
        data: None,
        error: Some(ReceiveError {
            code: Some(code.to_owned()),
            message: Some(message.into()),
        }),
    }
}
fn unavailable_code(code: &str) -> bool {
    matches!(code, "40001" | "54000" | "22023" | "08006")
}
fn mac(key: &[u8], domain: u8, challenge: &[u8; 32], body: &[u8]) -> Hmac<Sha256> {
    let Ok(mut m) = Hmac::<Sha256>::new_from_slice(key) else {
        panic!("HMAC-SHA256 accepts any key length");
    };
    m.update(&[domain]);
    m.update(FAMILY);
    m.update(challenge);
    m.update(body);
    m
}

/// Send exactly one entry-worker website enquiry over an already connected stream.
/// `key` is the caller-owned 64-byte ASCII hexadecimal key; it is not decoded.
/// The caller opens a fresh stream for each enquiry and discards it afterwards,
/// including when the operation is cancelled or times out after partial I/O.
pub async fn receive_website_enquiry<S>(
    io: &mut S,
    key: &[u8],
    sender_hash: &str,
    submission_id: &str,
    payload: &Value,
) -> ReceiveResult
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    receive_with_deadline(io, key, sender_hash, submission_id, payload, DEADLINE).await
}

/// Connect to the trusted local entry worker and authenticate its effective UID
/// before sending the enquiry. Provisioning must supply an independently trusted
/// absolute socket path, the correct stable nonroot worker UID, and a protected,
/// validated per-family key. The peer check only bounds this trusted input; it
/// does not establish trust in a caller-supplied path, UID, or key. The caller
/// retains ownership of `key`.
#[cfg(target_os = "linux")]
pub async fn receive_website_enquiry_unix(
    socket_path: &std::path::Path,
    expected_uid: u32,
    key: &[u8],
    sender_hash: &str,
    submission_id: &str,
    payload: &Value,
) -> ReceiveResult {
    use tokio::{net::UnixStream, time::timeout};

    if expected_uid == 0 || !socket_path.is_absolute() || !is_hex_key64(key) {
        return unavailable();
    }
    if global_sender_limiter()
        .check(sender_hash, Instant::now())
        .is_err()
    {
        return coded("54000");
    }
    let connected = timeout(Duration::from_secs(2), UnixStream::connect(socket_path)).await;
    let mut stream = match connected {
        Ok(Ok(stream)) => stream,
        _ => return unavailable(),
    };
    let credentials = match stream.peer_cred() {
        Ok(credentials) => credentials,
        Err(_) => return unavailable(),
    };
    if credentials.uid() != expected_uid {
        return unavailable();
    }
    receive_website_enquiry(&mut stream, key, sender_hash, submission_id, payload).await
}

async fn receive_with_deadline<S>(
    io: &mut S,
    key: &[u8],
    sender_hash: &str,
    submission_id: &str,
    payload: &Value,
    deadline: Duration,
) -> ReceiveResult
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if !is_hex_key64(key) {
        return unavailable();
    }
    let result = timeout(deadline, async {
        let mut request = BoundedRequest {
            bytes: Zeroizing::new(Vec::new()),
            exceeded: false,
        };
        request.bytes.extend_from_slice(OPERATION);
        request.bytes.push(0);
        if serde_json::to_writer(
            &mut request,
            &EnquiryArgs {
                p_sender_hash: sender_hash,
                p_submission_id: submission_id,
                p_payload: payload,
            },
        )
        .is_err()
        {
            if request.exceeded {
                return Ok::<_, io::Error>(coded("54000"));
            }
            return Err(io::ErrorKind::InvalidData.into());
        }
        let request = request.bytes;
        let mut challenge = [0u8; 32];
        io.read_exact(&mut challenge).await?;
        let length = u32::try_from(request.len()).map_err(|_| io::ErrorKind::InvalidData)?;
        io.write_all(&length.to_be_bytes()).await?;
        io.write_all(&mac(key, 1, &challenge, &request).finalize().into_bytes())
            .await?;
        io.write_all(&request).await?;
        let mut header = [0u8; 4 + TAG_LEN];
        io.read_exact(&mut header).await?;
        let size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        if size == 0 || size > MAX_RESPONSE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut response = Zeroizing::new(vec![0; size]);
        io.read_exact(&mut response).await?;
        mac(key, 2, &challenge, &response)
            .verify_slice(&header[4..])
            .map_err(|_| io::ErrorKind::PermissionDenied)?;
        let parsed: Value =
            serde_json::from_slice(&response).map_err(|_| io::ErrorKind::InvalidData)?;
        if parsed.get("data").is_none() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        match parsed.get("error") {
            Some(Value::Null) => Ok(ReceiveResult {
                data: parsed["data"].as_str().map(str::to_owned),
                error: None,
            }),
            Some(error) => match error.get("code").and_then(Value::as_str) {
                Some(code) if unavailable_code(code) => Ok(coded(code)),
                _ => Err(io::ErrorKind::InvalidData.into()),
            },
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    })
    .await;
    match result {
        Ok(Ok(reply)) => reply,
        _ => unavailable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::duplex;

    #[cfg(target_os = "linux")]
    struct TestSocketDir(std::path::PathBuf);

    #[cfg(target_os = "linux")]
    impl Drop for TestSocketDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(target_os = "linux")]
    fn test_socket_path() -> (TestSocketDir, std::path::PathBuf) {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::{fs, os::unix::fs::DirBuilderExt};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "luminovia-entry-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            match builder.create(&dir) {
                Ok(()) => {
                    let socket = dir.join("worker.sock");
                    return (TestSocketDir(dir), socket);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("test socket directory creation failed: {error}"),
            }
        }
    }

    #[cfg(target_os = "linux")]
    async fn test_effective_uid() -> u32 {
        use tokio::time::{Duration, timeout};
        timeout(Duration::from_secs(2), async {
            use tokio::net::UnixListener;
            let (_dir, path) = test_socket_path();
            let listener = UnixListener::bind(&path).unwrap();
            let client_path = path.clone();
            let client =
                tokio::spawn(async move { tokio::net::UnixStream::connect(client_path).await });
            let (peer, _) = listener.accept().await.unwrap();
            let uid = peer.peer_cred().unwrap().uid();
            client.await.unwrap().unwrap();
            uid
        })
        .await
        .expect("effective UID helper timed out")
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn unix_wrapper_rejects_peer_uid_before_writing_and_sanitizes_missing_socket() {
        use tokio::time::{Duration, timeout};
        timeout(Duration::from_secs(5), async {
            use tokio::{io::AsyncReadExt, net::UnixListener};
            let (_missing_dir, missing) = test_socket_path();
            let missing_result =
                receive_website_enquiry_unix(&missing, 1, &[b'a'; 64], "h", "i", &json!({})).await;
            assert_eq!(missing_result.error.unwrap().code.as_deref(), Some("08006"));

            let (_dir, path) = test_socket_path();
            let listener = UnixListener::bind(&path).unwrap();
            let client_path = path.clone();
            let uid = test_effective_uid().await;
            let server = tokio::spawn(async move {
                timeout(Duration::from_secs(2), async {
                    let (mut peer, _) = listener.accept().await.unwrap();
                    let mut first = [0u8; 1];
                    peer.read(&mut first).await.unwrap()
                })
                .await
                .expect("test server operation timed out")
            });
            let expected = if uid == u32::MAX { uid - 1 } else { uid + 1 };
            let got = receive_website_enquiry_unix(
                &client_path,
                expected,
                &[b'a'; 64],
                "h",
                "i",
                &json!({}),
            )
            .await;
            assert_eq!(got.error.unwrap().code.as_deref(), Some("08006"));
            let count = server.await.unwrap();
            assert_eq!(count, 0);
            assert_ne!(uid, expected);
        })
        .await
        .expect("peer UID rejection test timed out");
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn unix_wrapper_completes_authenticated_exchange() {
        use tokio::time::{Duration, timeout};
        timeout(Duration::from_secs(5), async {
            use tokio::{
                io::{AsyncReadExt, AsyncWriteExt},
                net::UnixListener,
            };
            let uid = test_effective_uid().await;
            if uid == 0 {
                // The Linux fixture must also run under a nonroot UID to exercise this branch.
                return;
            }
            let (_dir, path) = test_socket_path();
            let listener = UnixListener::bind(&path).unwrap();
            let client_path = path.clone();
            let key = [b'c'; 64];
            let server_key = key;
            let server = tokio::spawn(async move {
                timeout(Duration::from_secs(2), async {
                    let (mut peer, _) = listener.accept().await.unwrap();
                    let challenge = [8u8; 32];
                    peer.write_all(&challenge).await.unwrap();
                    let mut size = [0; 4];
                    peer.read_exact(&mut size).await.unwrap();
                    let size = u32::from_be_bytes(size) as usize;
                    let mut tag = [0; TAG_LEN];
                    peer.read_exact(&mut tag).await.unwrap();
                    let mut request = vec![0; size];
                    peer.read_exact(&mut request).await.unwrap();
                    mac(&server_key, 1, &challenge, &request)
                        .verify_slice(&tag)
                        .unwrap();
                    let reply = br#"{"data":"receipt","error":null}"#;
                    peer.write_all(&(reply.len() as u32).to_be_bytes())
                        .await
                        .unwrap();
                    peer.write_all(
                        &mac(&server_key, 2, &challenge, reply)
                            .finalize()
                            .into_bytes(),
                    )
                    .await
                    .unwrap();
                    peer.write_all(reply).await.unwrap();
                })
                .await
                .expect("test server operation timed out");
            });
            let result = receive_website_enquiry_unix(
                &client_path,
                uid,
                &key,
                "hash",
                "id",
                &json!({"name":"A"}),
            )
            .await;
            assert_eq!(result.data.as_deref(), Some("receipt"));
            assert!(result.error.is_none());
            server.await.unwrap();
        })
        .await
        .expect("authenticated exchange test timed out");
    }

    #[tokio::test]
    async fn signs_exact_request_and_verifies_reply() {
        let key = [b'a'; 64];
        let (mut client, mut server) = duplex(4096);
        let task = tokio::spawn(async move {
            let challenge = [7u8; 32];
            server.write_all(&challenge).await.unwrap();
            let mut len = [0; 4];
            server.read_exact(&mut len).await.unwrap();
            let n = u32::from_be_bytes(len) as usize;
            let mut tag = [0; 32];
            server.read_exact(&mut tag).await.unwrap();
            let mut data = vec![0; n];
            server.read_exact(&mut data).await.unwrap();
            assert_eq!(&data[..OPERATION.len() + 1], b"receive_website_enquiry\0");
            assert_eq!(
                &data[OPERATION.len() + 1..],
                br#"{"p_sender_hash":"hash","p_submission_id":"id","p_payload":{"name":"A"}}"#
            );
            assert_eq!(
                tag,
                [
                    0x47, 0x6b, 0x1f, 0x9c, 0xbe, 0x58, 0x58, 0xc2, 0x8b, 0xdd, 0x75, 0x31, 0x7c,
                    0xf1, 0xab, 0x8d, 0x57, 0x10, 0x27, 0xf6, 0x65, 0x03, 0xb1, 0xc9, 0x0f, 0x9a,
                    0xc8, 0xe1, 0xc7, 0x49, 0x6d, 0xfe
                ]
            );
            let body: Value = serde_json::from_slice(&data[OPERATION.len() + 1..]).unwrap();
            assert_eq!(
                body,
                json!({"p_sender_hash":"hash","p_submission_id":"id","p_payload":{"name":"A"}})
            );
            mac(&key, 1, &challenge, &data).verify_slice(&tag).unwrap();
            let reply = br#"{"data":"receipt","error":null}"#;
            server
                .write_all(&(reply.len() as u32).to_be_bytes())
                .await
                .unwrap();
            server
                .write_all(&mac(&key, 2, &challenge, reply).finalize().into_bytes())
                .await
                .unwrap();
            server.write_all(reply).await.unwrap();
        });
        let got =
            receive_website_enquiry(&mut client, &key, "hash", "id", &json!({"name":"A"})).await;
        assert_eq!(got.data.as_deref(), Some("receipt"));
        assert!(got.error.is_none());
        task.await.unwrap();
    }

    #[tokio::test]
    async fn rejects_bad_key_tampered_and_oversized_reply_and_maps_conflict() {
        let (mut c, _s) = duplex(64);
        assert_eq!(
            receive_website_enquiry(&mut c, b"bad", "x", "y", &json!({}))
                .await
                .error
                .unwrap()
                .code
                .as_deref(),
            Some("08006")
        );
        let key = [b'1'; 64];
        for mode in 0..6 {
            let (mut c, mut s) = duplex(256);
            let k = key;
            let task = tokio::spawn(async move {
                let challenge = [1u8; 32];
                s.write_all(&challenge).await.unwrap();
                let mut h = [0; 4];
                s.read_exact(&mut h).await.unwrap();
                let n = u32::from_be_bytes(h) as usize;
                let mut tag = [0; 32];
                s.read_exact(&mut tag).await.unwrap();
                let mut b = vec![0; n];
                s.read_exact(&mut b).await.unwrap();
                if mode == 0 || mode == 4 || mode == 5 {
                    let code = if mode == 0 {
                        "40001"
                    } else if mode == 4 {
                        "54000"
                    } else {
                        "22023"
                    };
                    let r = format!(
                        r#"{{"data":null,"error":{{"code":"{code}","message":"private"}}}}"#
                    );
                    s.write_all(&(r.len() as u32).to_be_bytes()).await.unwrap();
                    s.write_all(&mac(&k, 2, &challenge, r.as_bytes()).finalize().into_bytes())
                        .await
                        .unwrap();
                    s.write_all(r.as_bytes()).await.unwrap();
                } else {
                    let reply = br#"{"data":"receipt","error":null}"#;
                    let size = if mode == 1 {
                        (MAX_RESPONSE as u32) + 1
                    } else {
                        reply.len() as u32
                    };
                    s.write_all(&size.to_be_bytes()).await.unwrap();
                    let tag = mac(&k, 2, &challenge, reply).finalize().into_bytes();
                    if mode == 2 {
                        let mut wrong = tag;
                        wrong[0] ^= 1;
                        s.write_all(&wrong).await.unwrap();
                        s.write_all(reply).await.unwrap();
                    } else {
                        s.write_all(&tag).await.unwrap();
                        s.write_all(&reply[..1]).await.unwrap();
                    }
                }
            });
            let got = receive_website_enquiry(&mut c, &key, "x", "y", &json!({})).await;
            task.await.unwrap();
            if mode == 0 {
                assert_eq!(got.error.unwrap().message.as_deref(), Some(CONFLICT));
            } else if mode == 4 || mode == 5 {
                assert_eq!(
                    got.error.unwrap().code.as_deref(),
                    Some(if mode == 4 { "54000" } else { "22023" })
                );
            } else {
                assert_eq!(got.error.unwrap().code.as_deref(), Some("08006"));
            }
        }
    }

    #[tokio::test]
    async fn applies_deadline_and_sanitizes_untrusted_error_codes() {
        let key = [b'2'; 64];
        let (mut client, mut server) = duplex(64);
        server.write_all(&[0; 32]).await.unwrap();
        let got = receive_with_deadline(
            &mut client,
            &key,
            "x",
            "y",
            &json!({}),
            Duration::from_millis(10),
        )
        .await;
        assert_eq!(got.error.unwrap().code.as_deref(), Some("08006"));

        let (mut client, mut server) = duplex(512);
        let key_copy = key;
        let task = tokio::spawn(async move {
            let challenge = [5u8; 32];
            server.write_all(&challenge).await.unwrap();
            let mut n = [0; 4];
            server.read_exact(&mut n).await.unwrap();
            let mut tag = [0; 32];
            server.read_exact(&mut tag).await.unwrap();
            let mut b = vec![0; u32::from_be_bytes(n) as usize];
            server.read_exact(&mut b).await.unwrap();
            let reply = br#"{"data":null,"error":{"code":"secret payload","message":"private"}}"#;
            server
                .write_all(&(reply.len() as u32).to_be_bytes())
                .await
                .unwrap();
            server
                .write_all(&mac(&key_copy, 2, &challenge, reply).finalize().into_bytes())
                .await
                .unwrap();
            server.write_all(reply).await.unwrap();
        });
        let got = receive_website_enquiry(&mut client, &key, "x", "y", &json!({})).await;
        assert_eq!(got.error.unwrap().code.as_deref(), Some("08006"));
        task.await.unwrap();
    }

    #[tokio::test]
    async fn bounds_request_serialization_before_allocating_the_full_payload() {
        let (mut client, _server) = duplex(64);
        let payload = json!({"large":"x".repeat(MAX_REQUEST + 1)});
        let got = receive_website_enquiry(&mut client, &[b'3'; 64], "x", "y", &payload).await;
        assert_eq!(got.error.unwrap().code.as_deref(), Some("54000"));
    }

    #[test]
    fn sender_rate_limiter_enforces_quota_refill_disabled_and_bucket_cap() {
        let one = NonZeroU32::MIN;
        let limiter = SenderRateLimiter::new(true, NonZeroU32::new(60).unwrap(), one);
        let start = Instant::now();
        assert_eq!(limiter.check("sender-a", start), Ok(()));
        assert_eq!(limiter.check("sender-a", start), Err(1));
        assert_eq!(limiter.check("sender-b", start), Ok(()));
        assert_eq!(
            limiter.check("sender-a", start + Duration::from_secs(1)),
            Ok(())
        );

        for idx in 0..(MAX_RATE_LIMIT_BUCKETS + 32) {
            let _ = limiter.check(
                &format!("s-{idx}"),
                start + Duration::from_millis(idx as u64),
            );
        }
        assert!(limiter.buckets.lock().unwrap().len() <= MAX_RATE_LIMIT_BUCKETS);

        let disabled = SenderRateLimiter::new(false, one, one);
        assert_eq!(disabled.check("sender-a", start), Ok(()));
        assert_eq!(disabled.check("sender-a", start), Ok(()));
    }
}
