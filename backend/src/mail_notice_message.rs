//! Bounded deterministic MIME wire encoding for notification messages.
//! This module only serializes caller supplied fields; it does not compose or submit mail.

use base64::{Engine as _, engine::general_purpose::STANDARD};

const MAX_SUBJECT_BYTES: usize = 16 * 1024;
const MAX_HEADER_LINE_BYTES: usize = 998;
const WORD_PREFIX: &[u8] = b"=?UTF-8?B?";
const WORD_SUFFIX: &[u8] = b"?=";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MessageError {
    HeaderValue,
    SubjectControl,
    SubjectTooLarge,
    InvalidLease,
    MessageTooLarge,
}

/// Complete caller-provided fields. Date and Message-ID formatting remain with the caller.
#[derive(Clone, Copy)]
pub struct NoticeMessage<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub subject: &'a str,
    pub date: &'a str,
    pub message_id: &'a str,
    pub body: &'a str,
    /// Optional Academy lease as two UUIDs separated by one ASCII space.
    pub academy_lease: Option<&'a str>,
}

/// Encodes one bounded, single-part UTF-8 MIME message with terminal CRLF.
pub fn encode(message: NoticeMessage<'_>) -> Result<Vec<u8>, MessageError> {
    validate_from(message.from)?;
    validate_to(message.to)?;
    validate_date(message.date)?;
    validate_message_id(message.message_id)?;
    validate_header(message.from, 6)?;
    validate_header(message.to, 4)?;
    validate_header(message.date, 6)?;
    validate_header(message.message_id, 12)?;
    if message.subject.len() > MAX_SUBJECT_BYTES {
        return Err(MessageError::SubjectTooLarge);
    }
    if message.subject.chars().any(|c| c.is_control()) {
        return Err(MessageError::SubjectControl);
    }
    let lease = message
        .academy_lease
        .map(|raw| parse_lease(raw).ok_or(MessageError::InvalidLease))
        .transpose()?;

    // Predict canonicalization and transfer expansion before allocating.
    let Some(canonical_len) = canonical_body_len(message.body) else {
        return Err(MessageError::MessageTooLarge);
    };
    let Some(encoded_body_len) = canonical_len
        .div_ceil(3)
        .checked_mul(4)
        .and_then(|n| n.checked_add(canonical_len.div_ceil(57).saturating_mul(2)))
    else {
        return Err(MessageError::MessageTooLarge);
    };
    let subject_wire_len = encoded_subject_len(message.subject);
    let subject_words = encoded_words(message.subject);

    let mut out =
        Vec::with_capacity(256 + subject_wire_len + message.academy_lease.map_or(0, str::len));
    push_header(&mut out, b"From: ", message.from.as_bytes());
    push_header(&mut out, b"To: ", message.to.as_bytes());
    out.extend_from_slice(b"Subject: ");
    out.extend_from_slice(&subject_words);
    out.extend_from_slice(b"\r\nDate: ");
    out.extend_from_slice(message.date.as_bytes());
    out.extend_from_slice(b"\r\nMessage-ID: ");
    out.extend_from_slice(message.message_id.as_bytes());
    out.extend_from_slice(b"\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n");
    if let Some((id, token)) = lease {
        out.extend_from_slice(b"X-Luminovia-Notification-Lease: ");
        out.extend_from_slice(id.as_bytes());
        out.extend_from_slice(b"\r\n ");
        out.extend_from_slice(token.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"\r\n");
    if out.len().saturating_add(encoded_body_len) > crate::mail_smtp_transport::MAX_MESSAGE_BYTES {
        return Err(MessageError::MessageTooLarge);
    }

    let body_bytes = canonical_body(message.body);
    for chunk in body_bytes.chunks(57) {
        append_base64(chunk, &mut out);
        out.extend_from_slice(b"\r\n");
    }
    if out.len() > crate::mail_smtp_transport::MAX_MESSAGE_BYTES {
        return Err(MessageError::MessageTooLarge);
    }
    Ok(out)
}

fn validate_header(value: &str, prefix_len: usize) -> Result<(), MessageError> {
    if value.is_empty()
        || prefix_len.saturating_add(value.len()) > MAX_HEADER_LINE_BYTES
        || !value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
        || value.trim() != value
    {
        return Err(MessageError::HeaderValue);
    }
    Ok(())
}

fn mailbox(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    let Some((host, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    value.len() <= 254
        && !local.is_empty()
        && !local.contains("..")
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_{|}~".contains(&b) || b == 0x60)
        && !host.is_empty()
        && host
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && host
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && tld.len() >= 2
        && tld.len() <= 63
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
}

fn validate_from(value: &str) -> Result<(), MessageError> {
    let Some((name, address)) = value.strip_suffix('>').and_then(|v| v.rsplit_once(" <")) else {
        return Err(MessageError::HeaderValue);
    };
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'-')
        || !mailbox(address)
    {
        return Err(MessageError::HeaderValue);
    }
    Ok(())
}

fn validate_to(value: &str) -> Result<(), MessageError> {
    if mailbox(value) {
        Ok(())
    } else {
        Err(MessageError::HeaderValue)
    }
}

fn validate_date(value: &str) -> Result<(), MessageError> {
    let b = value.as_bytes();
    let zone_valid = if b.len() == 31 {
        matches!(b[26], b'+' | b'-') && b[27..31].iter().all(u8::is_ascii_digit)
    } else if b.len() == 29 {
        &b[26..29] == b"GMT"
    } else {
        false
    };
    let valid = (b.len() == 31 || b.len() == 29)
        && b.get(3..5) == Some(b", ")
        && b.get(7) == Some(&b' ')
        && b.get(11) == Some(&b' ')
        && b.get(16) == Some(&b' ')
        && b.get(25) == Some(&b' ')
        && zone_valid
        && b.get(19) == Some(&b':')
        && b.get(22) == Some(&b':')
        && b.iter().enumerate().all(|(i, v)| {
            if [3, 4, 7, 11, 16, 19, 22, 25, 26].contains(&i) {
                true
            } else if b.len() == 29 && (26..29).contains(&i) {
                v.is_ascii_alphabetic()
            } else if (5..7).contains(&i)
                || (12..16).contains(&i)
                || [17, 18, 20, 21, 23, 24].contains(&i)
                || (27..b.len()).contains(&i)
            {
                v.is_ascii_digit()
            } else if (0..3).contains(&i) || (8..11).contains(&i) {
                v.is_ascii_alphabetic()
            } else {
                false
            }
        })
        && matches!(
            &value[0..3],
            "Mon" | "Tue" | "Wed" | "Thu" | "Fri" | "Sat" | "Sun"
        )
        && matches!(
            &value[8..11],
            "Jan"
                | "Feb"
                | "Mar"
                | "Apr"
                | "May"
                | "Jun"
                | "Jul"
                | "Aug"
                | "Sep"
                | "Oct"
                | "Nov"
                | "Dec"
        );
    if valid {
        Ok(())
    } else {
        Err(MessageError::HeaderValue)
    }
}

fn validate_message_id(value: &str) -> Result<(), MessageError> {
    let Some(inner) = value.strip_prefix('<').and_then(|v| v.strip_suffix('>')) else {
        return Err(MessageError::HeaderValue);
    };
    let Some((local, host)) = inner.split_once('@') else {
        return Err(MessageError::HeaderValue);
    };
    let local_ok = !local.is_empty()
        && !local.contains("..")
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_{|}~".contains(&b) || b == 0x60);
    // The legacy worker derives this host from urlsplit().hostname, which
    // permits single-label, IPv4 and IPv6 loopback hosts as well as DNS names.
    let host_ok = if host.parse::<std::net::IpAddr>().is_ok() {
        true
    } else {
        !host.is_empty()
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 253
                    && label
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphanumeric)
                    && label
                        .as_bytes()
                        .last()
                        .is_some_and(u8::is_ascii_alphanumeric)
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
    };
    if local_ok && host_ok {
        Ok(())
    } else {
        Err(MessageError::HeaderValue)
    }
}

fn push_header(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
    out.extend_from_slice(name);
    out.extend_from_slice(value);
    out.extend_from_slice(b"\r\n");
}

fn canonical_body(body: &str) -> Vec<u8> {
    let bytes = body.as_bytes();
    let mut out = Vec::with_capacity(bytes.len().saturating_add(2));
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                out.extend_from_slice(b"\r\n");
                i += 1;
                if bytes.get(i) == Some(&b'\n') {
                    i += 1;
                }
            }
            b'\n' => {
                out.extend_from_slice(b"\r\n");
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    if !out.ends_with(b"\r\n") {
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn canonical_body_len(body: &str) -> Option<usize> {
    let b = body.as_bytes();
    let mut len = 0usize;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\r' => {
                len = len.checked_add(2)?;
                i += 1;
                if b.get(i) == Some(&b'\n') {
                    i += 1;
                }
            }
            b'\n' => {
                len = len.checked_add(2)?;
                i += 1;
            }
            _ => {
                len = len.checked_add(1)?;
                i += 1;
            }
        }
    }
    if len == 0 {
        Some(2)
    } else if body.ends_with('\r') || body.ends_with('\n') {
        Some(len)
    } else {
        len.checked_add(2)
    }
}

fn encoded_subject_len(subject: &str) -> usize {
    let mut total: usize = 0;
    let mut count: usize = 0;
    let mut at = 0;
    while at < subject.len() {
        let mut end = (at + if at == 0 { 39 } else { 45 }).min(subject.len());
        while !subject.is_char_boundary(end) {
            end -= 1;
        }
        total += 12 + subject[at..end].len().div_ceil(3) * 4;
        count += 1;
        at = end;
    }
    total + count.saturating_sub(1) * 3
}

/// RFC 2047 encoded words, folded at UTF-8 boundaries for a short header prefix.
/// Callers bound the header length before encoding.
pub fn encoded_words(subject: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(encoded_subject_len(subject));
    let bytes = subject.as_bytes();
    let mut at = 0;
    let mut first = true;
    while at < bytes.len() {
        let mut end = (at + if first { 39 } else { 45 }).min(bytes.len());
        while !subject.is_char_boundary(end) {
            end -= 1;
        }
        if !first {
            out.extend_from_slice(b"\r\n ");
        }
        out.extend_from_slice(WORD_PREFIX);
        append_base64(&bytes[at..end], &mut out);
        out.extend_from_slice(WORD_SUFFIX);
        at = end;
        first = false;
    }
    out
}

fn append_base64(input: &[u8], out: &mut Vec<u8>) {
    let mut buffer = [0u8; 76];
    if let Ok(written) = STANDARD.encode_slice(input, &mut buffer) {
        out.extend_from_slice(&buffer[..written]);
    } else {
        out.extend_from_slice(STANDARD.encode(input).as_bytes());
    }
}

fn parse_lease(value: &str) -> Option<(&str, &str)> {
    let mut parts = value.split(' ');
    let valid_uuid = |part: &str| {
        part.len() == 36
            && part.bytes().enumerate().all(|(i, b)| {
                if [8, 13, 18, 23].contains(&i) {
                    b == b'-'
                } else {
                    b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
                }
            })
    };
    match (parts.next(), parts.next(), parts.next()) {
        (Some(a), Some(b), None) if valid_uuid(a) && valid_uuid(b) => Some((a, b)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> NoticeMessage<'static> {
        NoticeMessage {
            from: "Luminovia <mail@example.test>",
            to: "person@example.test",
            subject: "Status update",
            date: "Mon, 14 Dec 2026 10:00:00 +0000",
            message_id: "<notice@example.test>",
            body: "Hello\nworld",
            academy_lease: None,
        }
    }

    fn decode_subject(wire: &[u8]) -> Vec<u8> {
        let marker = b"Subject: ";
        let start = wire
            .windows(marker.len())
            .position(|w| w == marker)
            .unwrap()
            + marker.len();
        let end = wire[start..]
            .windows(8)
            .position(|w| w == b"\r\nDate: ")
            .unwrap()
            + start;
        let unfolded = String::from_utf8_lossy(&wire[start..end]).replace("\r\n ", " ");
        let mut decoded = Vec::new();
        for word in unfolded.split(' ') {
            let payload = word
                .strip_prefix("=?UTF-8?B?")
                .unwrap()
                .strip_suffix("?=")
                .unwrap();
            decoded.extend_from_slice(&STANDARD.decode(payload).unwrap());
        }
        decoded
    }

    #[test]
    fn encodes_unicode_and_canonical_base64_body() {
        let mut message = sample();
        message.subject = "Änderung 🧑‍🏫";
        message.body = "Grüße\r\naus Berlin";
        let wire = encode(message).unwrap();
        assert!(wire.windows(10).any(|w| w == b"=?UTF-8?B?"));
        assert!(
            wire.windows(33)
                .any(|w| w == b"Content-Transfer-Encoding: base64")
        );
        assert!(wire.ends_with(b"\r\n"));
        let expected_body = b"Gr\xc3\xbc\xc3\x9fe\r\naus Berlin\r\n";
        let mut encoded_body = STANDARD.encode(expected_body).into_bytes();
        encoded_body.extend_from_slice(b"\r\n");
        assert!(wire.ends_with(&encoded_body));
        assert!(
            wire.iter()
                .enumerate()
                .all(|(i, byte)| *byte != b'\n' || i > 0 && wire[i - 1] == b'\r')
        );
    }

    #[test]
    fn wraps_base64_body_at_76_columns_and_round_trips_utf8() {
        let body = "Grüße 🧑‍🏫\n".repeat(80);
        let canonical = body
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', "\r\n");
        let canonical = if canonical.ends_with("\r\n") {
            canonical
        } else {
            format!("{canonical}\r\n")
        };
        let mut message = sample();
        message.body = &body;
        let wire = encode(message).unwrap();
        let start = wire.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let encoded_lines = wire[start..]
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        assert!(
            encoded_lines
                .iter()
                .all(|line| line.strip_suffix(b"\r").unwrap_or(line).len() <= 76)
        );
        let encoded = encoded_lines
            .iter()
            .flat_map(|line| line.iter().copied().filter(|b| *b != b'\r'))
            .collect::<Vec<_>>();
        assert_eq!(STANDARD.decode(encoded).unwrap(), canonical.as_bytes());
    }

    #[test]
    fn folds_subject_words_with_utf8_boundaries() {
        let subject = "🌍".repeat(80);
        let mut message = sample();
        message.subject = &subject;
        let wire = encode(message).unwrap();
        assert_eq!(decode_subject(&wire), subject.as_bytes());
        let header = wire
            .split(|b| *b == b'\n')
            .take_while(|line| !line.is_empty())
            .collect::<Vec<_>>();
        assert!(
            header
                .iter()
                .all(|line| line.strip_suffix(b"\r").unwrap_or(line).len() <= 76)
        );
        for line in header
            .iter()
            .filter(|line| line.starts_with(b"Subject: ") || line.starts_with(b" =?UTF-8?B?"))
        {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            for word in line
                .split(|b| *b == b' ')
                .filter(|word| word.starts_with(b"=?"))
            {
                assert!(word.len() <= 75);
            }
        }
    }

    #[test]
    fn rejects_header_injection_and_invalid_lease() {
        let mut message = sample();
        message.to = "person@example.test\r\nBcc: other@example.test";
        assert_eq!(encode(message), Err(MessageError::HeaderValue));
        let mut message = sample();
        message.academy_lease = Some("not-a-uuid token");
        assert_eq!(encode(message), Err(MessageError::InvalidLease));
    }

    #[test]
    fn keeps_lease_single_and_ascii_encoded_word_literal() {
        let mut message = sample();
        message.academy_lease =
            Some("01234567-89ab-cdef-0123-456789abcdef 11234567-89ab-cdef-0123-456789abcdef");
        message.subject = "=?UTF-8?B?SGk=?=";
        let wire = encode(message).unwrap();
        let lease = b"X-Luminovia-Notification-Lease: 01234567-89ab-cdef-0123-456789abcdef\r\n 11234567-89ab-cdef-0123-456789abcdef\r\n";
        assert!(wire.windows(lease.len()).any(|w| w == lease));
        let encoded_subject = format!(
            "=?UTF-8?B?{}?=",
            STANDARD.encode(message.subject.as_bytes())
        );
        assert!(
            wire.windows(encoded_subject.len())
                .any(|w| w == encoded_subject.as_bytes())
        );
        assert_eq!(decode_subject(&wire), message.subject.as_bytes());
    }

    #[test]
    fn empty_subject_and_body_are_valid() {
        let mut message = sample();
        message.body = "";
        message.subject = "";
        let wire = encode(message).unwrap();
        assert!(wire.windows(11).any(|w| w == b"Subject: \r\n"));
        assert!(wire.ends_with(b"DQo=\r\n"));
    }

    #[test]
    fn accepts_legacy_mailbox_bound_and_long_academy_message_id() {
        let mut message = sample();
        let local = "a".repeat(64);
        let domain = format!("{}.example.test", "b".repeat(176));
        message.to = Box::leak(format!("{local}@{domain}").into_boxed_str());
        message.message_id = Box::leak(
            format!("<academy-notification.01234567-89ab-cdef-0123-456789abcdef@{domain}>")
                .into_boxed_str(),
        );
        assert!(encode(message).is_ok());
    }

    #[test]
    fn accepts_legacy_gmt_and_numeric_date_forms() {
        let mut message = sample();
        message.date = "Mon, 14 Dec 2026 10:00:00 GMT";
        assert!(encode(message).is_ok());
        let mut message = sample();
        message.date = "Mon, 14 Dec 2026 10:00:00 -0530";
        assert!(encode(message).is_ok());
    }

    #[test]
    fn accepts_generated_message_ids_for_loopback_and_single_label_hosts() {
        for host in ["localhost", "127.0.0.1", "::1", "portal"] {
            let mut message = sample();
            let id = format!("<academy-notification.01234567-89ab-cdef-0123-456789abcdef@{host}>");
            message.message_id = &id;
            assert!(encode(message).is_ok(), "host {host}");
        }
    }

    #[test]
    fn rejects_message_id_host_injection_and_invalid_host_delimiters() {
        for id in [
            "<academy@host@evil>",
            "<academy@host;evil>",
            "<academy@host\r\nBcc: other@example.test>",
        ] {
            let mut message = sample();
            message.message_id = id;
            assert_eq!(encode(message), Err(MessageError::HeaderValue));
        }
    }

    #[test]
    fn rejects_message_over_transport_limit_before_body_allocation() {
        let body = "x".repeat(crate::mail_smtp_transport::MAX_MESSAGE_BYTES);
        let mut message = sample();
        message.body = &body;
        assert_eq!(encode(message), Err(MessageError::MessageTooLarge));
    }
}
