use axum::http::{HeaderMap, Method, header};

use luminovia_backend::invoice_repository::identity_worker::MailCheck;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Command {
    Status,
    Check(MailCheck),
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
    MailCheck::parse(body).map(Command::Check)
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
