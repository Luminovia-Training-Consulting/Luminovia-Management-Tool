use axum::http::{HeaderMap, Method, header};

pub(super) enum Command {
    Status,
    Check {
        protocol: String,
        send_to_self: bool,
    },
}

pub(super) fn parse(method: &Method, headers: &HeaderMap, body: &[u8]) -> Option<Command> {
    if method == Method::GET {
        return Some(Command::Status);
    }
    if method != Method::POST
        || headers.get_all(header::CONTENT_TYPE).iter().count() != 1
        || !headers
            .get(header::CONTENT_TYPE)?
            .to_str()
            .ok()?
            .split(';')
            .next()?
            .trim()
            .eq_ignore_ascii_case("application/json")
    {
        return None;
    }
    if body.len() > 2048 {
        return None;
    }
    let mut envelope = Vec::with_capacity(body.len() + 10);
    envelope.extend_from_slice(br#"{"input":"#);
    envelope.extend_from_slice(body);
    envelope.push(b'}');
    let value = luminovia_backend::invoice_repository::identity_worker::mail_test_input(&envelope);
    let input = value.as_object()?;
    Some(Command::Check {
        protocol: input.get("protocol")?.as_str()?.to_owned(),
        send_to_self: input
            .get("send_to_self")
            .is_some_and(|v| v.as_bool() == Some(true)),
    })
}

pub(super) fn valid_email(value: &str) -> bool {
    if value.len() > 254 || !value.is_ascii() {
        return false;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._%+-".contains(&b))
    {
        return false;
    }
    let Some((labels, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    !labels.is_empty()
        && labels
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        && (2..=63).contains(&tld.len())
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
}
