use std::io;

const BAD: &str = "unexpected native mail relay boundary";

pub(super) fn render(source: &str, native: &str) -> io::Result<String> {
    let start_marker = "\n  mail-relay:\n";
    let end_marker = "\n  # Transactional source";
    let Some(start) = source.find(start_marker) else {
        return Err(invalid());
    };
    let content_start = start + 1 + "  mail-relay:\n".len();
    let Some(end) = source[content_start..]
        .find(end_marker)
        .map(|i| content_start + i)
    else {
        return Err(invalid());
    };
    let section = &source[content_start..end];
    let suffix = &source[end..];
    if source[start + 1..].contains(start_marker)
        || !suffix[1..]
            .split_once('\n')
            .is_some_and(|(_, rest)| rest.starts_with("  db:\n"))
        || section.lines().any(super::edge::service_header)
        || native.lines().skip(1).any(super::edge::service_header)
        || !native.starts_with("  mail-relay:\n")
        || !native.ends_with('\n')
        || ["python", "mail-relay.py", "SERVICE_ROLE_KEY"]
            .iter()
            .any(|bad| native.contains(bad))
    {
        return Err(invalid());
    }
    let mut output = String::with_capacity(source.len() - (end - start - 1) + native.len());
    output.push_str(&source[..start + 1]);
    output.push_str(native);
    output.push_str(&source[end + 1..]);
    Ok(output)
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, BAD)
}
