//! Optional isolated GoTrue bridge for already authorized account receipts.
//! Only the explicitly provisioned Linux container can serve the private socket.
#[cfg(target_os = "linux")]
mod removal_auth {
    //! One private socket, one worker UID and one authenticated command per stream.
    //! No process arguments or request fields select an origin or credential.
    mod credential {
        //! Validate the operator's private mounts and reject accidental substitution
        //! of a general service JWT. Only GoTrue has the key to verify the signature.
        use super::{Result, UID, denied, now};
        use axum::http::HeaderValue;
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        use serde::Deserialize;
        use std::{
            fs::OpenOptions,
            io::Read,
            os::unix::fs::{MetadataExt, OpenOptionsExt},
        };
        use zeroize::Zeroizing;

        /// Open before checking metadata. Do not follow links or block on a FIFO.
        pub(super) fn read(path: &str, limit: usize) -> Result<Zeroizing<Vec<u8>>> {
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)?;
            let meta = file.metadata()?;
            if !meta.is_file()
                || meta.uid() != UID
                || meta.nlink() != 1
                || meta.mode() & 0o7777 != 0o600
                || !(1..=limit as u64 + 1).contains(&meta.len())
            {
                return Err(denied());
            }
            let mut bytes = Zeroizing::new(Vec::with_capacity(limit + 2));
            file.take(limit as u64 + 2).read_to_end(&mut bytes)?;
            if bytes.last() == Some(&b'\n') {
                bytes.pop();
            }
            if bytes.is_empty() || bytes.len() > limit {
                return Err(denied());
            }
            Ok(bytes)
        }

        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Header<'a> {
            alg: &'a str,
            typ: &'a str,
        }

        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Claims<'a> {
            role: &'a str,
            aud: &'a str,
            installation_id: &'a str,
            iat: u64,
            exp: u64,
            #[serde(default)]
            nbf: u64,
            #[serde(rename = "iss", default)]
            _issuer: &'a str,
        }

        fn segment(value: Option<&str>) -> Result<Zeroizing<Vec<u8>>> {
            let bytes = URL_SAFE_NO_PAD
                .decode(value.ok_or_else(denied)?)
                .map_err(|_| denied())?;
            Ok(Zeroizing::new(bytes))
        }

        /// Check the exact claims and lifetime on each exchange. There is no
        /// service-role fallback, signing secret, user subject or impersonation path.
        pub(super) fn bearer(installation: &str) -> Result<HeaderValue> {
            let raw = read("/run/credentials/auth.jwt", 16 * 1024)?;
            let token = std::str::from_utf8(&raw).map_err(|_| denied())?;
            let mut parts = token.split('.');
            let header = segment(parts.next())?;
            let payload = segment(parts.next())?;
            if segment(parts.next())?.len() != 32 || parts.next().is_some() {
                return Err(denied());
            }
            let header: Header<'_> = serde_json::from_slice(&header).map_err(|_| denied())?;
            let claims: Claims<'_> = serde_json::from_slice(&payload).map_err(|_| denied())?;
            let clock = now()?;
            if header.alg != "HS256"
                || header.typ != "JWT"
                || claims.role != "luminovia_removal_auth"
                || claims.aud != "authenticated"
                || claims.installation_id != installation
                || claims.iat == 0
                || claims.iat > clock
                || claims.nbf > clock
                || claims.exp <= clock + 10
                || claims.exp > claims.iat + 86_400
            {
                return Err(denied());
            }
            let value = Zeroizing::new(format!("Bearer {token}"));
            let mut bearer = HeaderValue::from_bytes(value.as_bytes()).map_err(|_| denied())?;
            bearer.set_sensitive(true);
            Ok(bearer)
        }
    }
    mod provider {
        //! Fixed loopback GoTrue API inside Auth's network namespace. Each request
        //! gets a new connection. No DNS, proxies, redirects or automatic retries.
        use super::{Result, denied};
        use axum::{
            body::Bytes,
            http::{HeaderValue, Method, Request, StatusCode, header},
        };
        use http_body_util::{BodyExt, Full, Limited};
        use hyper::client::conn::http1;
        use hyper_util::rt::TokioIo;
        use jiff::Timestamp;
        use luminovia_backend::identifiers::UserId;
        use luminovia_backend::removal_identity::fingerprint;
        use serde::Deserialize;
        use std::{net::Ipv4Addr, time::Duration};
        use tokio::{net::TcpStream, task::JoinSet, time::timeout};

        #[derive(Deserialize)]
        struct User<'a> {
            id: &'a str,
            created_at: &'a str,
        }

        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Code {
            Number(u16),
            Text(String),
        }

        #[derive(Deserialize)]
        struct Failure {
            code: Option<Code>,
            error_code: Option<String>,
        }

        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Empty {}

        enum Outcome {
            Absent,
            Present,
            Acknowledged,
        }

        /// Match both the current and legacy Supabase error fields. A generic 404
        /// or HTML error from another service cannot establish account absence.
        fn missing(data: &[u8]) -> Result<Outcome> {
            let failure: Failure = serde_json::from_slice(data).map_err(|_| denied())?;
            match (failure.code, failure.error_code.as_deref()) {
                (Some(Code::Text(code)), None | Some("user_not_found"))
                    if code == "user_not_found" =>
                {
                    Ok(Outcome::Absent)
                }
                (None | Some(Code::Number(404)), Some("user_not_found")) => Ok(Outcome::Absent),
                _ => Err(denied()),
            }
        }

        /// Parse a strict RFC 3339 instant (no annotations, omitted seconds, non-`±HH:MM` offsets, `>= 24h` offsets, or `:60`).
        fn parse_rfc3339(s: &str) -> Option<Timestamp> {
            let b = s.as_bytes();
            if b.len() < 20
                || !b[..4].iter().all(u8::is_ascii_digit)
                || b[4] != b'-'
                || !b[5..7].iter().all(u8::is_ascii_digit)
                || b[7] != b'-'
                || !b[8..10].iter().all(u8::is_ascii_digit)
                || !matches!(b[10], b'T' | b't' | b' ')
                || !b[11..13].iter().all(u8::is_ascii_digit)
                || b[13] != b':'
                || !b[14..16].iter().all(u8::is_ascii_digit)
                || b[16] != b':'
                || !b[17..19].iter().all(u8::is_ascii_digit)
                || b[17] >= b'6'
            {
                return None;
            }
            let mut i = 19;
            if b.get(i) == Some(&b'.') {
                i += 1;
                let frac_start = i;
                while b.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                if i == frac_start {
                    return None;
                }
            }
            let offset_ok = match &b[i..] {
                [b'Z' | b'z'] => true,
                [b'+' | b'-', h1, h2, b':', m1, m2] => {
                    h1.is_ascii_digit()
                        && h2.is_ascii_digit()
                        && m1.is_ascii_digit()
                        && m2.is_ascii_digit()
                        && (*h1 - b'0') * 10 + (*h2 - b'0') < 24
                        && (*m1 - b'0') * 10 + (*m2 - b'0') < 60
                }
                _ => false,
            };
            if !offset_ok {
                return None;
            }
            s.parse::<Timestamp>().ok()
        }

        /// PostgreSQL stores timestamps at microsecond precision. Compare exact
        /// integer epoch microseconds to the digest included in the reviewed plan.
        fn verify_user(body: &[u8], target: UserId, expected: &str) -> Result<Outcome> {
            let user: User<'_> = serde_json::from_slice(body).map_err(|_| denied())?;
            let timestamp = parse_rfc3339(user.created_at).ok_or_else(denied)?;
            let nanos = timestamp.as_nanosecond();
            if user.id != target.to_string() || nanos % 1000 != 0 {
                return Err(denied());
            }
            let micros = i64::try_from(nanos / 1000).map_err(|_| denied())?;
            if fingerprint(user.id, micros) != expected {
                return Err(denied());
            }
            Ok(Outcome::Present)
        }

        /// A typed ID is the only variable part of the origin-form request target.
        /// Dropping the local JoinSet cancels the HTTP driver on timeout or disconnect.
        async fn exchange(
            token: &HeaderValue,
            target: UserId,
            expected: &str,
            delete: bool,
        ) -> Result<Outcome> {
            let body = if delete {
                Bytes::from_static(br#"{"should_soft_delete":false}"#)
            } else {
                Bytes::new()
            };
            let request = Request::builder()
                .method(if delete { Method::DELETE } else { Method::GET })
                .uri(format!("/admin/users/{target}"))
                .header(header::HOST, "127.0.0.1:9999")
                .header(header::AUTHORIZATION, token.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-supabase-api-version", "2024-01-01")
                .header(header::CONNECTION, "close")
                .body(Full::new(body))
                .map_err(|_| denied())?;
            let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, 9999)).await?;
            let (mut sender, connection) = http1::handshake(TokioIo::new(socket))
                .await
                .map_err(|_| denied())?;
            let mut driver = JoinSet::new();
            driver.spawn(connection);
            let response = sender.send_request(request).await.map_err(|_| denied())?;
            let status = response.status();
            let json = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(';').next())
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
            let body = Limited::new(response.into_body(), 256 * 1024)
                .collect()
                .await
                .map_err(|_| denied())?
                .to_bytes();
            match status {
                StatusCode::NOT_FOUND if json => missing(&body),
                StatusCode::OK | StatusCode::NO_CONTENT if delete && body.is_empty() => {
                    Ok(Outcome::Acknowledged)
                }
                StatusCode::OK
                    if json && delete && serde_json::from_slice::<Empty>(&body).is_ok() =>
                {
                    Ok(Outcome::Acknowledged)
                }
                StatusCode::OK if json => verify_user(&body, target, expected),
                _ => Err(denied()),
            }
        }

        async fn call(
            token: &HeaderValue,
            target: UserId,
            expected: &str,
            delete: bool,
        ) -> Result<Outcome> {
            timeout(
                Duration::from_secs(2),
                exchange(token, target, expected, delete),
            )
            .await
            .map_err(|_| denied())?
        }

        /// The nil UUID is reserved for a non-mutating check of the admin credential.
        pub(super) async fn health(token: &HeaderValue) -> Result<()> {
            if !matches!(
                call(token, UserId::from_bytes([0; 16]), "", false).await?,
                Outcome::Absent
            ) {
                return Err(denied());
            }
            Ok(())
        }

        /// An unexpected identity incarnation always fails the operation.
        pub(super) async fn present(
            token: &HeaderValue,
            target: UserId,
            expected: &str,
        ) -> Result<bool> {
            match call(token, target, expected, false).await? {
                Outcome::Absent => Ok(false),
                Outcome::Present => Ok(true),
                Outcome::Acknowledged => Err(denied()),
            }
        }

        /// An empty DELETE acknowledgement is valid but never proves absence. Require
        /// a fresh authenticated GET before signing any successful removal response.
        pub(super) async fn remove(
            token: &HeaderValue,
            target: UserId,
            expected: &str,
        ) -> Result<()> {
            call(token, target, expected, true).await?;
            if present(token, target, expected).await? {
                return Err(denied());
            }
            Ok(())
        }
    }
    use hmac::{Hmac, KeyInit, Mac};
    use luminovia_backend::identifiers::UserId;
    use serde::Deserialize;
    use sha2::Sha256;
    use std::{
        env, fs,
        io::{self, ErrorKind},
        os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{UnixListener, UnixStream},
        time::timeout,
    };
    use zeroize::Zeroizing;

    type Result<T> = io::Result<T>;
    const UID: u32 = 10002;
    const DIRECTORY: &str = "/run/luminovia-removal-auth";
    const SOCKET: &str = "/run/luminovia-removal-auth/auth.sock";
    const HEALTH: u8 = 1;
    const ABSENT: u8 = 2;
    const PRESENT: u8 = 3;

    fn denied() -> io::Error {
        ErrorKind::PermissionDenied.into()
    }

    fn now() -> Result<u64> {
        Ok(SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| denied())?
            .as_secs())
    }

    /// Use only canonical UUIDs. The nil identifier is reserved for health probes.
    fn identifier(value: &str) -> Result<UserId> {
        let id = value.parse::<UserId>().map_err(|_| denied())?;
        if id.as_bytes() == &[0; 16] || id.to_string() != value {
            return Err(denied());
        }
        Ok(id)
    }

    struct Bridge {
        installation: String,
        worker: u32,
        key: Zeroizing<Vec<u8>>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Verb {
        Inspect,
        Remove,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Probe {
        Health,
    }

    /// These tuple lengths are fixed by the Rust removal executor. Health can
    /// only perform a single read against the reserved nil UUID.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Command {
        Health([Probe; 1]),
        Identity(Verb, String, String, String, String, String, String, u64),
    }

    impl Bridge {
        /// Bind the MAC to the worker protocol version and a single server nonce.
        fn mac(&self, domain: u8, nonce: &[u8; 32], data: &[u8]) -> Result<Hmac<Sha256>> {
            let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).map_err(|_| denied())?;
            mac.update(&[domain]);
            mac.update(b"removal-auth-v1");
            mac.update(nonce);
            mac.update(data);
            Ok(mac)
        }

        async fn handle(&self, mut stream: UnixStream) -> Result<()> {
            if stream.peer_cred()?.uid() != self.worker {
                return Err(denied());
            }
            let mut nonce = [0u8; 32];
            getrandom::fill(&mut nonce).map_err(|_| denied())?;
            stream.write_all(&nonce).await?;
            let mut proof = [0u8; 32];
            let data = timeout(Duration::from_secs(1), async {
                let length = stream.read_u32().await? as usize;
                if !(1..=1024).contains(&length) {
                    return Err(denied());
                }
                stream.read_exact(&mut proof).await?;
                let mut data = Zeroizing::new(vec![0; length]);
                stream.read_exact(&mut data).await?;
                Ok(data)
            })
            .await
            .map_err(|_| denied())??;
            self.mac(1, &nonce, &data)?
                .verify_slice(&proof)
                .map_err(|_| denied())?;
            let (installation, command): (String, Command) =
                serde_json::from_slice(&data).map_err(|_| denied())?;
            if installation != self.installation {
                return Err(denied());
            }
            // Extra bytes and disconnects cancel work. A provider request already
            // in flight remains ambiguous until a later authenticated inspection.
            let mut extra = [0; 1];
            let status = tokio::select! {
                biased;
                _ = stream.read(&mut extra) => return Err(denied()),
                result = self.execute(command) => result?,
            };
            let mut reply = self.mac(2, &nonce, &proof)?;
            reply.update(&[status]);
            stream.write_u8(status).await?;
            stream.write_all(&reply.finalize().into_bytes()).await?;
            stream.shutdown().await
        }

        /// The worker signs its verified actor, session, operation, permit, exact
        /// identity incarnation and a short deadline while holding the SQL locks.
        async fn execute(&self, command: Command) -> Result<u8> {
            let token = credential::bearer(&self.installation)?;
            let Command::Identity(verb, actor, session, operation, permit, target, expected, until) =
                command
            else {
                let Command::Health([Probe::Health]) = command else {
                    return Err(denied());
                };
                provider::health(&token).await?;
                return Ok(HEALTH);
            };
            let target = identifier(&target)?;
            identifier(&session)?;
            let clock = now()?;
            if identifier(&actor)? == target
                || identifier(&operation)? == identifier(&permit)?
                || expected.len() != 64
                || !expected
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                || !(clock + 7..=clock + 12).contains(&until)
            {
                return Err(denied());
            }
            if !provider::present(&token, target, &expected).await? {
                return Ok(ABSENT);
            }
            if matches!(verb, Verb::Inspect) {
                return Ok(PRESENT);
            }
            if now()? + 4 >= until {
                return Err(denied());
            }
            provider::remove(&token, target, &expected).await?;
            Ok(ABSENT)
        }
    }

    fn check_socket(meta: &fs::Metadata, gid: u32) -> Result<()> {
        if !meta.file_type().is_socket()
            || meta.uid() != UID
            || meta.gid() != gid
            || meta.mode() & 0o7777 != 0o660
        {
            return Err(denied());
        }
        Ok(())
    }

    /// A directory lock excludes a second owner before reclaiming any stale socket.
    /// The directory has no group write permission and is outside all Edge mounts.
    pub(super) async fn run() -> Result<()> {
        let mut args = env::args_os().skip(1);
        let health = match args.next() {
            None => false,
            Some(flag) if flag == "--health" && args.next().is_none() => true,
            _ => return Err(denied()),
        };
        let me = UnixStream::pair()?.0.peer_cred()?;
        let gid = me.gid();
        let (dir, meta) = tokio::task::spawn_blocking(|| -> Result<(fs::File, fs::Metadata)> {
            let dir = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(DIRECTORY)?;
            let meta = dir.metadata()?;
            Ok((dir, meta))
        })
        .await
        .map_err(|_| denied())??;
        if me.uid() != UID
            || gid == 0
            || meta.uid() != UID
            || meta.gid() != gid
            || meta.mode() & 0o7777 != 0o750
        {
            return Err(denied());
        }
        let worker = env::var("LUMINOVIA_REMOVAL_UID")
            .map_err(|_| denied())?
            .parse::<u32>()
            .map_err(|_| denied())?;
        let installation = env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| denied())?;
        identifier(&installation)?;
        let key = tokio::task::spawn_blocking(|| credential::read("/run/credentials/auth.key", 64))
            .await
            .map_err(|_| denied())??;
        if matches!(worker, 0 | 10001 | UID | u32::MAX)
            || key.len() != 64
            || !key.iter().all(u8::is_ascii_hexdigit)
        {
            return Err(denied());
        }
        let token = tokio::task::spawn_blocking({
            let installation = installation.clone();
            move || credential::bearer(&installation)
        })
        .await
        .map_err(|_| denied())??;
        if health {
            check_socket(&tokio::fs::symlink_metadata(SOCKET).await?, gid)?;
            return provider::health(&token).await;
        }
        drop(token);
        let bridge = Bridge {
            installation,
            worker,
            key,
        };
        let _dir = tokio::task::spawn_blocking(move || {
            dir.try_lock().map_err(|_| denied())?;
            Ok::<_, io::Error>(dir)
        })
        .await
        .map_err(|_| denied())??;
        match tokio::fs::symlink_metadata(SOCKET).await {
            Ok(meta) => {
                check_socket(&meta, gid)?;
                tokio::fs::remove_file(SOCKET).await?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let listener = UnixListener::bind(SOCKET)?;
        tokio::fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o660)).await?;
        check_socket(&tokio::fs::symlink_metadata(SOCKET).await?, gid)?;
        loop {
            let (stream, _) = listener.accept().await?;
            // Every error closes just this connection without emitting a receipt.
            let _ = timeout(Duration::from_secs(7), bridge.handle(stream)).await;
        }
    }
}
#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    if removal_auth::run().await.is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        // No provider responses, identities or secrets are written to logs.
        eprintln!("removal auth unavailable");
        std::process::ExitCode::FAILURE
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("removal auth requires Linux");
    std::process::ExitCode::FAILURE
}
