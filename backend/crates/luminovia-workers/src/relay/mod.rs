//! Private SMTP and control listeners. Credentials and leases are resolved by
//! the mail worker over authenticated IPC, never by a database service key.
mod control {
    //! Private HTTP control plane for bounded mail connection checks.
    use super::Config;
    use axum::{
        Router,
        body::Bytes,
        extract::Request,
        extract::State,
        http::{HeaderMap, HeaderValue, StatusCode, header},
        middleware::{self, Next},
        response::{IntoResponse, Response},
        routing::{get, post},
    };
    use hmac::{Hmac, KeyInit, Mac};
    use luminovia_domain::hex::is_lower_hex;
    use serde::Deserialize;
    use serde_json::{Value, json};
    use sha2::Sha256;
    use std::sync::Arc;
    use tokio::{
        sync::Semaphore,
        time::{Duration, timeout},
    };

    type HmacSha256 = Hmac<Sha256>;
    const MAX_BODY: usize = 1024;

    #[derive(Clone)]
    struct Guard(Arc<Semaphore>);

    pub(super) fn router(config: Arc<Config>) -> Router {
        Router::new()
            .route("/connection-test", post(connection_test))
            .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
            .layer(middleware::from_fn_with_state(
                Guard(Arc::new(Semaphore::new(16))),
                guard,
            ))
            .route("/health", get(health))
            .with_state(config)
    }

    async fn guard(State(guard): State<Guard>, request: Request, next: Next) -> Response {
        let Ok(_permit) = guard.0.try_acquire_owned() else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        match timeout(Duration::from_secs(85), next.run(request)).await {
            Ok(response) => response,
            Err(_) => StatusCode::REQUEST_TIMEOUT.into_response(),
        }
    }

    async fn health(
        axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    ) -> Response {
        if !peer.ip().is_loopback() {
            return StatusCode::NOT_FOUND.into_response();
        }
        match super::ipc::call("mail_worker_health", json!({})).await {
            Ok(Value::Bool(true)) => response(StatusCode::OK, json!({"status":"ok"}), None, None),
            _ => response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"status":"unavailable"}),
                None,
                None,
            ),
        }
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RequestBody {
        test_id: String,
        recipient: Option<String>,
    }

    async fn connection_test(
        State(config): State<Arc<Config>>,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        if body.is_empty() || body.len() > MAX_BODY {
            return response(
                StatusCode::BAD_REQUEST,
                json!({"error":"invalid_request"}),
                None,
                None,
            );
        }
        if headers.get_all(header::CONTENT_TYPE).iter().count() != 1
            || headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_none_or(|v| v.split(';').next() != Some("application/json"))
        {
            return response(
                StatusCode::BAD_REQUEST,
                json!({"error":"invalid_request"}),
                None,
                None,
            );
        }
        let direct = std::env::var("PORTAL_RUST_MAIL_ADMIN_INGRESS").as_deref() == Ok("1");
        if headers
            .get_all(if direct {
                "x-mail-check"
            } else {
                "authorization"
            })
            .iter()
            .count()
            != 1
        {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        let request_tag = if direct {
            let Some(tag) = headers
                .get("x-mail-check")
                .and_then(|v| v.to_str().ok())
                .filter(|v| is_lower_hex(v, 64))
            else {
                return response(
                    StatusCode::UNAUTHORIZED,
                    json!({"error":"unauthorized"}),
                    None,
                    None,
                );
            };
            let expected = sign(
                config.control_token.as_bytes(),
                &[b"mail-check-v1\0", &body],
            );
            if !super::equal(tag.as_bytes(), expected.as_bytes()) {
                return response(
                    StatusCode::UNAUTHORIZED,
                    json!({"error":"unauthorized"}),
                    None,
                    None,
                );
            }
            Some(tag.to_owned())
        } else {
            let expected = format!("Bearer {}", config.control_token);
            let supplied = headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if !super::equal(supplied.as_bytes(), expected.as_bytes()) {
                return response(
                    StatusCode::UNAUTHORIZED,
                    json!({"error":"unauthorized"}),
                    None,
                    None,
                );
            }
            None
        };
        let parsed: RequestBody = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => {
                return response(
                    StatusCode::BAD_REQUEST,
                    json!({"error":"invalid_request"}),
                    None,
                    None,
                );
            }
        };
        if !super::uuid(&parsed.test_id.to_ascii_lowercase())
            || parsed
                .recipient
                .as_deref()
                .is_some_and(|r| r.len() > 254 || !super::mailbox(r))
        {
            return response(
                StatusCode::BAD_REQUEST,
                json!({"error":"invalid_request"}),
                None,
                None,
            );
        }
        let result = super::connection_test(&parsed.test_id, parsed.recipient.as_deref()).await;
        response(
            StatusCode::OK,
            result,
            request_tag
                .as_deref()
                .map(str::as_bytes)
                .map(<[u8]>::to_vec),
            Some(config.control_token.as_bytes()),
        )
    }

    fn response(
        status: StatusCode,
        value: Value,
        request_tag: Option<Vec<u8>>,
        key: Option<&[u8]>,
    ) -> Response {
        let bytes =
            serde_json::to_vec(&value).unwrap_or_else(|_| b"{\"error\":\"unavailable\"}".to_vec());
        let mut result = (status, bytes.clone()).into_response();
        let headers = result.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        if let Some(tag) = request_tag {
            let signature = sign(
                key.unwrap_or_default(),
                &[b"mail-result-v1\0", &tag, &bytes],
            );
            if let Ok(value) = HeaderValue::from_str(&signature) {
                headers.insert("x-mail-result", value);
            }
        }
        result
    }
    fn sign(key: &[u8], parts: &[&[u8]]) -> String {
        let Ok(mut mac) = HmacSha256::new_from_slice(key) else {
            return String::new();
        };
        for part in parts {
            mac.update(part);
        }
        let bytes = mac.finalize().into_bytes();
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
}
mod inbound;
mod ipc;
mod message {
    use super::{Failure, Outcome};
    use luminovia_db::mail_notice_message::encoded_words;
    use luminovia_db::mail_smtp_transport::MAX_MESSAGE_BYTES as MAX_MESSAGE;
    use serde_json::Value;
    use std::time::SystemTime;
    const LEASE: &str = "X-Luminovia-Notification-Lease";

    type PreparedMessage = (Vec<u8>, Option<(String, String)>);

    /// Validate bounded headers, replace From, and extract a single academy lease.
    pub(super) fn prepare(raw: &[u8], settings: &Value, academy: bool) -> Outcome<PreparedMessage> {
        if raw.is_empty() || raw.len() > MAX_MESSAGE {
            return Err(Failure::Protocol);
        }
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or(Failure::Protocol)?;
        let header = std::str::from_utf8(&raw[..split]).map_err(|_| Failure::Protocol)?;
        let body = &raw[split + 4..];
        let sender = settings
            .get("sender_email")
            .and_then(Value::as_str)
            .filter(|s| super::mailbox(s))
            .ok_or(Failure::Config)?;
        let sender_name = settings
            .get("sender_name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if sender_name.len() > 256 || sender_name.chars().any(|c| c.is_control()) {
            return Err(Failure::Config);
        }
        let mut lease = None;
        let mut output = Vec::with_capacity(raw.len() + sender_name.len() + sender.len() + 64);
        let mut from_seen = false;
        let mut lease_count = 0;
        let mut keep_continuation = None;
        for line in header.split("\r\n") {
            if line.contains(['\r', '\n', '\0']) {
                return Err(Failure::Protocol);
            }
            if line.starts_with([' ', '\t']) {
                if keep_continuation.ok_or(Failure::Protocol)? {
                    output.extend_from_slice(line.as_bytes());
                    output.extend_from_slice(b"\r\n");
                }
                continue;
            }
            keep_continuation = Some(true);
            let (key, value) = line.split_once(':').ok_or(Failure::Protocol)?;
            if key.is_empty()
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            {
                return Err(Failure::Protocol);
            }
            if key.eq_ignore_ascii_case("from") {
                if from_seen {
                    return Err(Failure::Protocol);
                }
                from_seen = true;
                keep_continuation = Some(false);
                continue;
            }
            if key.eq_ignore_ascii_case(LEASE) {
                lease_count += 1;
                keep_continuation = None;
                let value = value.trim();
                if value.len() > 80 {
                    return Err(Failure::Scope);
                }
                let mut parts = value.split(' ');
                let id = parts.next().unwrap_or("");
                let token = parts.next().unwrap_or("");
                if parts.next().is_some() || !super::uuid(id) || !super::uuid(token) {
                    return Err(Failure::Scope);
                }
                lease = Some((id.to_owned(), token.to_owned()));
                continue;
            }
            output.extend_from_slice(line.as_bytes());
            output.extend_from_slice(b"\r\n");
        }
        if academy && lease_count != 1 {
            return Err(Failure::Scope);
        }
        if !academy && lease_count != 0 {
            return Err(Failure::Protocol);
        }
        if !sender_name.is_ascii() || sender_name.contains("=?") {
            output.extend_from_slice(b"From: ");
            output.extend_from_slice(&encoded_words(sender_name));
            output.extend_from_slice(format!("\r\n <{sender}>\r\n").as_bytes());
        } else if !sender_name.is_empty() {
            output.extend_from_slice(
                format!("From: \"{}\" <{}>\r\n", escape(sender_name), sender).as_bytes(),
            );
        } else {
            output.extend_from_slice(format!("From: {}\r\n", sender).as_bytes());
        }
        output.extend_from_slice(b"\r\n");
        output.extend_from_slice(body);
        if output.len() > MAX_MESSAGE {
            return Err(Failure::Protocol);
        }
        Ok((output, lease))
    }

    pub(super) fn probe(recipient: &str) -> Vec<u8> {
        let now = httpdate::fmt_http_date(SystemTime::now());
        format!("To: {recipient}\r\nSubject: Portal SMTP-Test / SMTP test\r\nDate: {now}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nDein Portal hat diese Testnachricht =C3=BCber den gespeicherten SMTP-=\r\nTransport gesendet.\r\nYour portal sent this test message using the saved SMTP transport.\r\n").into_bytes()
    }

    fn escape(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }
}
mod network;
mod outbound {
    use super::network::{connect, secure};
    use super::{Failure, Outcome};
    use serde_json::{Value, json};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        time::{Duration, timeout},
    };

    use luminovia_db::mail_smtp_transport::MAX_MESSAGE_BYTES as LIMIT;
    async fn line<S: AsyncReadExt + Unpin>(s: &mut S) -> Outcome<(u16, Vec<u8>)> {
        let mut b = Vec::with_capacity(128);
        loop {
            let x = timeout(Duration::from_secs(8), s.read_u8())
                .await
                .map_err(|_| Failure::Timeout)?
                .map_err(|_| Failure::Protocol)?;
            b.push(x);
            // RFC 5321 limits a complete SMTP response line to 512 octets.
            if b.len() > 512 {
                return Err(Failure::Protocol);
            }
            if b.ends_with(b"\r\n") {
                break;
            }
        }
        if b.len() < 5
            || !b[..3].iter().all(u8::is_ascii_digit)
            || (b.len() > 5 && !matches!(b[3], b' ' | b'-'))
            || b[3..b.len() - 2]
                .iter()
                .any(|c| *c < 0x20 && *c != b'\t' || *c == 0x7f)
        {
            return Err(Failure::Protocol);
        }
        let code = std::str::from_utf8(&b[..3])
            .ok()
            .and_then(|x| x.parse().ok())
            .ok_or(Failure::Protocol)?;
        Ok((code, b))
    }
    async fn reply<S: AsyncReadExt + Unpin>(s: &mut S) -> Outcome<u16> {
        let (mut c, mut b) = line(s).await?;
        let mut n = 0;
        while b.get(3) == Some(&b'-') {
            if n == 99 {
                return Err(Failure::Protocol);
            }
            let (d, x) = line(s).await?;
            if c != d {
                return Err(Failure::Protocol);
            }
            c = d;
            b = x;
            n += 1;
        }
        Ok(c)
    }
    async fn cmd<S: AsyncReadExt + AsyncWriteExt + Unpin>(s: &mut S, c: &[u8]) -> Outcome<u16> {
        timeout(Duration::from_secs(8), async {
            s.write_all(c).await?;
            s.write_all(b"\r\n").await?;
            s.flush().await
        })
        .await
        .map_err(|_| Failure::Timeout)?
        .map_err(|_| Failure::Connect)?;
        reply(s).await
    }

    #[derive(Default)]
    struct Capabilities {
        starttls: bool,
        plain: bool,
        login: bool,
    }
    async fn hello<S: AsyncReadExt + AsyncWriteExt + Unpin>(s: &mut S) -> Outcome<Capabilities> {
        timeout(Duration::from_secs(8), async {
            s.write_all(b"EHLO luminovia.internal\r\n").await?;
            s.flush().await
        })
        .await
        .map_err(|_| Failure::Timeout)?
        .map_err(|_| Failure::Connect)?;
        let mut caps = Capabilities::default();
        for _ in 0..100 {
            let (code, bytes) = line(s).await?;
            if (400..600).contains(&code) {
                return Err(Failure::Rejected(code));
            }
            if code != 250 || !matches!(bytes.get(3), Some(b' ' | b'-' | b'\r')) {
                return Err(Failure::Protocol);
            }
            let text = String::from_utf8_lossy(&bytes[4..]).to_ascii_uppercase();
            let mut words = text.split_ascii_whitespace();
            match words.next() {
                Some("STARTTLS") => caps.starttls = true,
                Some("AUTH") => {
                    for word in words {
                        match word {
                            "PLAIN" => caps.plain = true,
                            "LOGIN" => caps.login = true,
                            _ => (),
                        }
                    }
                }
                _ => (),
            }
            if bytes[3] != b'-' {
                return Ok(caps);
            }
        }
        Err(Failure::Protocol)
    }
    async fn login<S: AsyncReadExt + AsyncWriteExt + Unpin>(
        s: &mut S,
        user: &str,
        pass: &str,
    ) -> Outcome<()> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let caps = hello(s).await?;
        if caps.plain {
            let auth = STANDARD.encode(format!("\0{user}\0{pass}"));
            let mut code = cmd(s, format!("AUTH PLAIN {auth}").as_bytes()).await?;
            if code == 334 {
                code = cmd(s, auth.as_bytes()).await?;
            }
            if matches!(code, 235 | 503) {
                return Ok(());
            }
            if !caps.login || code == 535 {
                return Err(Failure::Authentication);
            }
        }
        if caps.login
            && cmd(s, b"AUTH LOGIN").await? == 334
            && cmd(s, STANDARD.encode(user).as_bytes()).await? == 334
            && cmd(s, STANDARD.encode(pass).as_bytes()).await? == 235
        {
            return Ok(());
        }
        Err(Failure::Authentication)
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    fn timeout_failure(data_started: &AtomicBool) -> Failure {
        if data_started.load(Ordering::Acquire) {
            Failure::Uncertain
        } else {
            Failure::Timeout
        }
    }
    type Message<'a> = (&'a str, &'a [u8], Option<(&'a str, &'a str)>);
    pub(super) async fn smtp(settings: &Value, message: Option<Message<'_>>) -> Outcome<()> {
        let data_started = AtomicBool::new(false);
        timeout(Duration::from_secs(55), async {
            super::check_transport(settings, false)?;
            let host = settings["host"].as_str().ok_or(Failure::Config)?;
            let port = settings["port"]
                .as_u64()
                .and_then(|v| u16::try_from(v).ok())
                .ok_or(Failure::Config)?;
            let security = settings["security"].as_str().ok_or(Failure::Config)?;
            let user = settings["username"].as_str().ok_or(Failure::Config)?;
            let pass = settings["password"].as_str().ok_or(Failure::Config)?;
            let sender = settings["sender_email"].as_str().unwrap_or_default();
            if (message.is_some() && !super::mailbox(sender)) || user.is_empty() || pass.is_empty()
            {
                return Err(Failure::Config);
            }
            let tcp = connect(host, port).await?;
            if security == "implicit_tls" {
                let mut s = secure(host, tcp).await?;
                deliver(&mut s, settings, message, user, pass, sender, &data_started).await
            } else if security == "starttls" {
                let mut s = tcp;
                if reply(&mut s).await? != 220 {
                    return Err(Failure::Protocol);
                }
                if !hello(&mut s).await?.starttls {
                    return Err(Failure::Protocol);
                }
                if cmd(&mut s, b"STARTTLS").await? != 220 {
                    return Err(Failure::Tls);
                }
                let mut s = secure(host, s).await?;
                deliver(&mut s, settings, message, user, pass, sender, &data_started).await
            } else {
                Err(Failure::Config)
            }
        })
        .await
        .map_err(|_| timeout_failure(&data_started))?
    }
    async fn deliver<S: AsyncReadExt + AsyncWriteExt + Unpin>(
        s: &mut S,
        settings: &Value,
        message: Option<Message<'_>>,
        user: &str,
        pass: &str,
        sender: &str,
        data_started: &AtomicBool,
    ) -> Outcome<()> {
        if settings["security"] == "implicit_tls" && reply(s).await? != 220 {
            return Err(Failure::Protocol);
        }
        login(s, user, pass).await?;
        let Some((recipient, raw, lease)) = message else {
            if cmd(s, b"NOOP").await? != 250 {
                return Err(Failure::Protocol);
            };
            return Ok(());
        };
        if raw.len() > LIMIT || !super::mailbox(recipient) {
            return Err(Failure::Protocol);
        }
        if let Some((id, token)) = lease {
            let authorized = super::ipc::call(
                "authorize_academy_notification_email",
                json!({"p_id":id,"p_lease_token":token,"p_recipient":recipient,
                   "p_transport_version":settings["version"]}),
            )
            .await?;
            if authorized != Value::Bool(true) {
                return Err(Failure::Scope);
            }
        }
        submit(s, sender, recipient, raw, data_started).await
    }

    // The development capture address is fixed. It never receives provider credentials.
    pub(super) async fn capture(raw: &[u8], recipient: &str) -> Outcome<()> {
        if raw.is_empty() || raw.len() > LIMIT || !super::mailbox(recipient) {
            return Err(Failure::Protocol);
        }
        let data_started = AtomicBool::new(false);
        let mut stream = timeout(
            Duration::from_secs(8),
            tokio::net::TcpStream::connect(("mailpit", 1025)),
        )
        .await
        .map_err(|_| Failure::Timeout)?
        .map_err(|_| Failure::Connect)?;
        if reply(&mut stream).await? != 220 {
            return Err(Failure::Protocol);
        }
        hello(&mut stream).await?;
        submit(
            &mut stream,
            "no-reply@example.invalid",
            recipient,
            raw,
            &data_started,
        )
        .await
    }

    pub(super) async fn submit<S: AsyncReadExt + AsyncWriteExt + Unpin>(
        s: &mut S,
        sender: &str,
        recipient: &str,
        raw: &[u8],
        data_started: &AtomicBool,
    ) -> Outcome<()> {
        match cmd(s, format!("MAIL FROM:<{sender}>").as_bytes()).await? {
            250 | 251 => (),
            code @ 400..=599 => return Err(Failure::Rejected(code)),
            _ => return Err(Failure::Protocol),
        }
        match cmd(s, format!("RCPT TO:<{recipient}>").as_bytes()).await? {
            250 | 251 => (),
            code @ 400..=599 => return Err(Failure::Rejected(code)),
            _ => return Err(Failure::Protocol),
        }
        match cmd(s, b"DATA").await? {
            354 => data_started.store(true, Ordering::Release),
            code @ 400..=599 => return Err(Failure::Rejected(code)),
            _ => return Err(Failure::Protocol),
        }
        let mut data = Vec::with_capacity(raw.len() + 4);
        for l in raw.split_inclusive(|b| *b == b'\n') {
            if l.starts_with(b".") {
                data.push(b'.')
            }
            data.extend_from_slice(l)
        }
        if !data.ends_with(b"\r\n") {
            data.extend_from_slice(b"\r\n")
        }
        data.extend_from_slice(b".\r\n");
        s.write_all(&data).await.map_err(|_| Failure::Uncertain)?;
        s.flush().await.map_err(|_| Failure::Uncertain)?;
        match reply(s).await.map_err(|_| Failure::Uncertain)? {
            250 => Ok(()),
            code @ 400..=599 => Err(Failure::Rejected(code)),
            _ => Err(Failure::Uncertain),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use tokio::io::{AsyncBufReadExt, BufReader};

        #[test]
        fn timeout_classification_depends_on_data_phase() {
            let started = AtomicBool::new(false);
            assert!(timeout_failure(&started) == Failure::Timeout);
            started.store(true, Ordering::Release);
            assert!(timeout_failure(&started) == Failure::Uncertain);
        }

        #[tokio::test]
        async fn submit_marks_data_started_only_after_354_and_maps_post_data_timeout_to_uncertain()
        {
            let (mut client, server) = tokio::io::duplex(4096);
            let server_task = tokio::spawn(async move {
                let mut reader = BufReader::new(server);
                let mut buf = String::new();
                reader.read_line(&mut buf).await.unwrap();
                reader.get_mut().write_all(b"250 OK\r\n").await.unwrap();
                buf.clear();
                reader.read_line(&mut buf).await.unwrap();
                reader.get_mut().write_all(b"250 OK\r\n").await.unwrap();
                buf.clear();
                reader.read_line(&mut buf).await.unwrap();
                reader
                    .get_mut()
                    .write_all(b"354 Start mail input\r\n")
                    .await
                    .unwrap();
                tokio::time::sleep(Duration::from_millis(200)).await;
            });
            let data_started = AtomicBool::new(false);
            let outcome = timeout(
                Duration::from_millis(60),
                submit(
                    &mut client,
                    "a@example.invalid",
                    "b@example.invalid",
                    b"Subject: hi\r\n\r\nhello",
                    &data_started,
                ),
            )
            .await
            .map_err(|_| timeout_failure(&data_started));
            assert!(data_started.load(Ordering::Acquire));
            assert!(matches!(outcome, Err(Failure::Uncertain)));
            let _ = server_task.await;

            // Timeout before 354 remains Failure::Timeout.
            let (mut client, server) = tokio::io::duplex(4096);
            let server_task = tokio::spawn(async move {
                let mut reader = BufReader::new(server);
                let mut buf = String::new();
                let _ = reader.read_line(&mut buf).await;
                tokio::time::sleep(Duration::from_millis(200)).await;
            });
            let data_started = AtomicBool::new(false);
            let outcome = timeout(
                Duration::from_millis(60),
                submit(
                    &mut client,
                    "a@example.invalid",
                    "b@example.invalid",
                    b"Subject: hi\r\n\r\nhello",
                    &data_started,
                ),
            )
            .await
            .map_err(|_| timeout_failure(&data_started));
            assert!(!data_started.load(Ordering::Acquire));
            assert!(matches!(outcome, Err(Failure::Timeout)));
            let _ = server_task.await;
        }
    }
}
use serde_json::{Value, json};
use std::{process::ExitCode, sync::Arc, time::Duration};
use subtle::ConstantTimeEq;
use tokio::{net::TcpListener, sync::Semaphore, time::timeout};

type Outcome<T> = Result<T, Failure>;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Failure {
    Connect,
    Tls,
    Authentication,
    Protocol,
    Timeout,
    Changed,
    Config,
    Uncertain,
    Rejected(u16),
    Scope,
}
impl Failure {
    fn code(self) -> &'static str {
        match self {
            Self::Connect => "connect_failed",
            Self::Tls => "tls_failed",
            Self::Authentication => "authentication_failed",
            Self::Timeout | Self::Uncertain => "timeout",
            Self::Changed => "configuration_changed",
            Self::Config => "configuration_unavailable",
            Self::Protocol | Self::Rejected(_) | Self::Scope => "protocol_failed",
        }
    }
}

struct Config {
    username: String,
    password: String,
    control_token: String,
    capture_auth_while_unconfigured: bool,
    academy_notifications: bool,
}
impl Config {
    fn load() -> Outcome<Self> {
        ipc::validate()?;
        let secret = |suffix: &str| {
            std::env::var(format!("PORTAL_MAIL_RELAY_{suffix}"))
                .ok()
                .filter(|s| !s.is_empty() && s.len() <= 8192 && !s.contains(['\r', '\n']))
                .ok_or(Failure::Config)
        };
        let username = secret("USERNAME")?;
        if !mailbox(&username) {
            return Err(Failure::Config);
        }
        Ok(Self {
            username,
            password: secret("PASSWORD")?,
            control_token: secret("CONTROL_TOKEN")?,
            capture_auth_while_unconfigured: std::env::var("PORTAL_MAIL_RELAY_CAPTURE_PENDING")
                .as_deref()
                == Ok("true"),
            academy_notifications: std::env::var("PORTAL_MAIL_RELAY_ACADEMY_NOTIFICATIONS")
                .as_deref()
                == Ok("true"),
        })
    }
}

fn equal(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}
fn uuid(s: &str) -> bool {
    luminovia_domain::identifiers::is_uuid_lower(s)
}
fn mailbox(s: &str) -> bool {
    s.len() <= 254
        && s.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
        && s.bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'<' | b'>'))
}
fn check_transport(settings: &Value, require_enabled: bool) -> Outcome<()> {
    let username = settings["username"].as_str().ok_or(Failure::Config)?;
    let password = settings["password"].as_str().ok_or(Failure::Config)?;
    if (require_enabled && settings["enabled"] != true)
        || !settings["host"].as_str().is_some_and(network::valid_host)
        || !settings["port"]
            .as_u64()
            .is_some_and(|p| (1..=65535).contains(&p))
        || !matches!(
            settings["security"].as_str(),
            Some("implicit_tls" | "starttls")
        )
        || username.is_empty()
        || username.len() > 254
        || !username.bytes().all(|c| (32..=126).contains(&c))
        || (settings["protocol"] == "imap" && !mailbox(username))
        || password.is_empty()
        || password.chars().count() > 1024
        || password.chars().any(char::is_control)
    {
        return Err(Failure::Config);
    }
    Ok(())
}

async fn submit(raw: &[u8], recipient: &str, settings: &Value, academy: bool) -> Outcome<()> {
    if raw.len() > 4 * 1024 * 1024 || !mailbox(recipient) {
        return Err(Failure::Protocol);
    }
    if !settings["sender_email"].as_str().is_some_and(mailbox) {
        return Err(Failure::Config);
    }
    let (bytes, ticket) = message::prepare(raw, settings, academy)?;
    let lease = ticket.as_ref().map(|(a, b)| (a.as_str(), b.as_str()));
    if academy != lease.is_some() {
        return Err(Failure::Scope);
    }
    outbound::smtp(settings, Some((recipient, &bytes, lease))).await
}
async fn deliver(config: &Config, raw: &[u8], recipient: &str, auth_listener: bool) -> Outcome<()> {
    let settings = ipc::call("get_mail_delivery_transport", json!({})).await?;
    if auth_listener && config.capture_auth_while_unconfigured && settings["enabled"] == false {
        return outbound::capture(raw, recipient).await;
    }
    check_transport(&settings, true)?;
    submit(
        raw,
        recipient,
        &settings,
        !auth_listener && config.academy_notifications,
    )
    .await
}

async fn probe(claim: &mut Value, recipient: Option<&str>) -> Outcome<()> {
    check_transport(claim, false)?;
    match (claim["protocol"].as_str(), recipient) {
        (Some("smtp"), Some(address)) if mailbox(address) => {
            claim["sender_name"] = json!("");
            submit(&message::probe(address), address, claim, false).await
        }
        (Some("smtp"), None) => outbound::smtp(claim, None).await,
        (Some("imap"), None) => network::imap(claim).await,
        _ => Err(Failure::Protocol),
    }
}
async fn connection_test(id: &str, recipient: Option<&str>) -> Value {
    let failed = |code: &str| json!({"status":"failed","error_code":code});
    let Ok(mut claim) = ipc::call("claim_mail_connection_test", json!({"p_test_id":id})).await
    else {
        return failed(Failure::Config.code());
    };
    if claim["status"] != "running" {
        let code = claim["error_code"].as_str().unwrap_or_default();
        return failed(
            [
                Failure::Connect,
                Failure::Tls,
                Failure::Authentication,
                Failure::Protocol,
                Failure::Timeout,
                Failure::Changed,
            ]
            .into_iter()
            .map(Failure::code)
            .find(|&v| v == code)
            .unwrap_or(Failure::Config.code()),
        );
    }
    let result = timeout(Duration::from_secs(18), probe(&mut claim, recipient))
        .await
        .unwrap_or(Err(Failure::Timeout));
    let saved=ipc::call("complete_mail_connection_test",json!({"p_test_id":id,"p_success":result.is_ok(),"p_error_code":result.err().map(Failure::code)})).await;
    match (saved, result) {
        (Err(_), _) => failed(Failure::Config.code()),
        (_, Err(e)) => failed(e.code()),
        (Ok(Value::Bool(true)), _) => json!({"status":"succeeded","error_code":null}),
        (Ok(Value::Bool(false)), _) => failed(Failure::Changed.code()),
        _ => failed(Failure::Config.code()),
    }
}
const BUSY_REPLY: &[u8] = b"421 4.3.2 Service busy, try again later\r\n";
const MAX_ACTIVE_SMTP: usize = 2;
const MAX_REJECT_TASKS: usize = 8;
const RELAY_DRAIN_TIMEOUT: Duration = Duration::from_secs(25);

async fn reject_busy(mut stream: tokio::net::TcpStream) {
    use tokio::io::AsyncWriteExt;
    let _ = timeout(Duration::from_secs(2), async {
        stream.write_all(BUSY_REPLY).await?;
        stream.shutdown().await
    })
    .await;
}

async fn wait_shutdown(mut shutdown: tokio::sync::watch::Receiver<bool>) {
    while !*shutdown.borrow_and_update() {
        if shutdown.changed().await.is_err() {
            return;
        }
    }
}

async fn listen(
    listener: TcpListener,
    config: Arc<Config>,
    auth: bool,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> std::io::Result<()> {
    let limit = Arc::new(Semaphore::new(MAX_ACTIVE_SMTP));
    let reject_limit = Arc::new(Semaphore::new(MAX_REJECT_TASKS));
    let mut tasks = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = wait_shutdown(shutdown.clone()) => break,
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {},
            accepted = listener.accept() => {
                let (stream, _) = accepted?;
                match limit.clone().try_acquire_owned() {
                    Ok(permit) => {
                        let config = config.clone();
                        tasks.spawn(async move {
                            let _permit = permit;
                            let _ = inbound::handle(&config, stream, auth).await;
                        });
                    }
                    Err(_) => {
                        if let Ok(reject_permit) = reject_limit.clone().try_acquire_owned() {
                            tasks.spawn(async move {
                                let _permit = reject_permit;
                                reject_busy(stream).await;
                            });
                        }
                    }
                }
            }
        }
    }
    let _ = shutdown.borrow_and_update();
    drop(listener);
    if timeout(RELAY_DRAIN_TIMEOUT, async {
        while tasks.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        tasks.abort_all();
        let _ = timeout(Duration::from_secs(2), async {
            while tasks.join_next().await.is_some() {}
        })
        .await;
    }
    Ok(())
}
async fn run(config: Arc<Config>) -> std::io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    let auth = TcpListener::bind("127.0.0.1:2525").await?;
    let notices = TcpListener::bind("0.0.0.0:2526").await?;
    let http = TcpListener::bind("0.0.0.0:8080").await?;
    let mut terminate = signal(SignalKind::terminate())?;
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let signal_task = tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => {},
            _ = tokio::signal::ctrl_c() => {},
        }
        let _ = stop_tx.send(true);
    });
    let result = tokio::try_join!(
        listen(auth, config.clone(), true, stop_rx.clone()),
        listen(notices, config.clone(), false, stop_rx.clone()),
        async {
            axum::serve(
                http,
                control::router(config)
                    .into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .with_graceful_shutdown(wait_shutdown(stop_rx))
            .await
        }
    );
    signal_task.abort();
    result?;
    Ok(())
}
pub async fn serve() -> ExitCode {
    let Ok(config) = Config::load() else {
        eprintln!("mail relay configuration unavailable");
        return ExitCode::FAILURE;
    };
    if run(Arc::new(config)).await.is_err() {
        eprintln!("mail relay unavailable");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
pub async fn health() -> ExitCode {
    if let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()
        && let Ok(response) = client.get("http://127.0.0.1:8080/health").send().await
        && response.status() == reqwest::StatusCode::OK
    {
        return ExitCode::SUCCESS;
    }
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn saturated_smtp_listener_sends_421_and_closes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            reject_busy(stream).await;
        });
        let mut client = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut buf = Vec::new();
        timeout(Duration::from_secs(1), client.read_to_end(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(buf, BUSY_REPLY);
        server.await.unwrap();
    }
}
