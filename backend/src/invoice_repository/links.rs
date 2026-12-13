//! Shared meeting URL validation for delivery and calendar entries.
pub(super) fn secure_url(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    if s.chars().count() > 2000
        || s.chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\\'))
    {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some((host, port)) = authority.split_once(':') {
        if port.len() > 5
            || !port.bytes().all(|b| b.is_ascii_digit())
            || !port.parse::<u16>().is_ok_and(|p| p > 0)
        {
            return false;
        }
        host
    } else {
        authority
    };
    host.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && host
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
}

pub(super) fn reachable(name: &str, email: &str, phone: &str) -> bool {
    if name.trim_matches(' ').is_empty() {
        return false;
    }
    if !email.contains('\\')
        && !email.chars().any(char::is_whitespace)
        && let Some((local, domain)) = email.split_once('@')
        && !local.is_empty()
        && !domain.contains('@')
        && domain.len() > 2
        && domain.as_bytes()[1..domain.len() - 1].contains(&b'.')
    {
        return true;
    }
    if !(3..=50).contains(&phone.len()) {
        return false;
    }
    let digits: String = phone.chars().filter(|c| !" ()./-".contains(*c)).collect();
    let number = digits.strip_prefix('+').unwrap_or(&digits);
    (3..=20).contains(&number.len()) && number.bytes().all(|c| c.is_ascii_digit())
}
