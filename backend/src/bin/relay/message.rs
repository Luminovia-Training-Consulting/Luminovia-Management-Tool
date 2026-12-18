use super::{Failure, Outcome};
use luminovia_backend::mail_notice_message::encoded_words;
use luminovia_backend::mail_smtp_transport::MAX_MESSAGE_BYTES as MAX_MESSAGE;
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
