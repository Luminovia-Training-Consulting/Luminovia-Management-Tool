use std::io;

const BAD: &str = "unexpected native mail relay boundary";

pub(super) fn render(source: &str, native: &str) -> io::Result<String> {
    let end_marker = "\n  # Transactional source";
    if native.lines().skip(1).any(super::edge::service_header)
        || !native.starts_with("  mail-relay:\n")
        || !native.ends_with('\n')
        || ["python", "mail-relay.py", "SERVICE_ROLE_KEY"]
            .iter()
            .any(|bad| native.contains(bad))
    {
        return Err(invalid());
    }
    let start_marker = "\n  mail-relay:\n";
    if let Some(start) = source.find(start_marker) {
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
        {
            return Err(invalid());
        }
        let mut output = String::with_capacity(source.len() - (end - start - 1) + native.len());
        output.push_str(&source[..start + 1]);
        output.push_str(native);
        output.push_str(&source[end + 1..]);
        return Ok(output);
    }

    // Cutover base compose already omits the retired Python mail-relay service:
    // insert the reviewed native relay service immediately before db.
    let Some(end) = source.find(end_marker) else {
        return Err(invalid());
    };
    let suffix = &source[end..];
    if source[end + end_marker.len()..].contains(end_marker)
        || source
            .lines()
            .any(|line| line.strip_prefix("  mail-relay:").is_some())
        || !suffix[1..]
            .split_once('\n')
            .is_some_and(|(_, rest)| rest.starts_with("  db:\n"))
    {
        return Err(invalid());
    }
    let services_header = "\nservices:\n";
    let Some(svc_pos) = source.find(services_header) else {
        return Err(invalid());
    };
    let between = &source[svc_pos + services_header.len()..end + 1];
    if between
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
    {
        return Err(invalid());
    }
    let mut output = String::with_capacity(source.len() + native.len());
    output.push_str(&source[..end + 1]);
    output.push_str(native);
    output.push_str(&source[end + 1..]);
    Ok(output)
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, BAD)
}
