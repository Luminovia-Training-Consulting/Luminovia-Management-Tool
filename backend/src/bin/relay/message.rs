use super::{Failure, Outcome};
use serde_json::Value;
use std::time::{Duration, SystemTime};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

const MAX_MESSAGE: usize = 4 * 1024 * 1024;
const LEASE: &str = "X-Luminovia-Notification-Lease";

/// Validate bounded headers, replace From, and extract a single academy lease.
pub(super) fn prepare(
    raw: &[u8],
    settings: &Value,
    academy: bool,
) -> Outcome<(Vec<u8>, Option<(String, String)>)> {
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
    if !sender_name.is_empty() {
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
    format!("To: {recipient}\r\nSubject: Portal SMTP-Test / SMTP test\r\nDate: {now}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nDein Portal hat diese Testnachricht über den gespeicherten SMTP-Transport gesendet.\r\nYour portal sent this test message using the saved SMTP transport.\r\n").into_bytes()
}

pub(super) async fn capture(raw: &[u8], recipient: &str) -> Outcome<()> {
    if raw.is_empty() || raw.len() > MAX_MESSAGE || !super::mailbox(recipient) {
        return Err(Failure::Protocol);
    }
    let mut stream = timeout(
        Duration::from_secs(8),
        TcpStream::connect(("mailpit", 1025)),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Connect)?;
    smtp_reply(&mut stream, &[220]).await?;
    smtp_write(&mut stream, b"EHLO luminovia.invalid\r\n").await?;
    smtp_reply(&mut stream, &[250]).await?;
    smtp_write(&mut stream, b"MAIL FROM:<no-reply@example.invalid>\r\n").await?;
    smtp_reply(&mut stream, &[250]).await?;
    smtp_write(&mut stream, format!("RCPT TO:<{recipient}>\r\n").as_bytes()).await?;
    smtp_reply(&mut stream, &[250, 251]).await?;
    smtp_write(&mut stream, b"DATA\r\n").await?;
    smtp_reply(&mut stream, &[354]).await?;
    let mut data = Vec::with_capacity(raw.len() + 16);
    for line in raw.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(b".") {
            data.push(b'.');
        }
        data.extend_from_slice(line);
    }
    if !data.ends_with(b"\r\n") {
        data.extend_from_slice(b"\r\n");
    }
    data.extend_from_slice(b".\r\n");
    // Once DATA is submitted the server may accept it even if its final reply is lost.
    smtp_write(&mut stream, &data)
        .await
        .map_err(|_| Failure::Uncertain)?;
    smtp_reply(&mut stream, &[250])
        .await
        .map_err(|_| Failure::Uncertain)?;
    let _ = timeout(Duration::from_secs(8), stream.write_all(b"QUIT\r\n")).await;
    Ok(())
}

async fn smtp_write(stream: &mut TcpStream, bytes: &[u8]) -> Outcome<()> {
    timeout(Duration::from_secs(8), stream.write_all(bytes))
        .await
        .map_err(|_| Failure::Timeout)?
        .map_err(|_| Failure::Connect)
}

async fn smtp_reply(stream: &mut TcpStream, expected: &[u16]) -> Outcome<()> {
    let mut all = Vec::new();
    loop {
        let mut line = Vec::new();
        loop {
            let mut byte = [0u8; 1];
            timeout(Duration::from_secs(8), stream.read_exact(&mut byte))
                .await
                .map_err(|_| Failure::Timeout)?
                .map_err(|_| Failure::Protocol)?;
            line.push(byte[0]);
            if line.len() > 2048 {
                return Err(Failure::Protocol);
            }
            if line.ends_with(b"\r\n") {
                break;
            }
        }
        if all.len() + line.len() > 8192 {
            return Err(Failure::Protocol);
        }
        if line.len() < 5 || !line[..3].iter().all(u8::is_ascii_digit) {
            return Err(Failure::Protocol);
        }
        let code: u16 = std::str::from_utf8(&line[..3])
            .map_err(|_| Failure::Protocol)?
            .parse()
            .map_err(|_| Failure::Protocol)?;
        let more = line[3] == b'-';
        if !more {
            if expected.contains(&code) {
                return Ok(());
            }
            return Err(if (400..600).contains(&code) {
                Failure::Rejected(code)
            } else {
                Failure::Protocol
            });
        }
        all.extend_from_slice(&line);
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}
