/// Extract unique OpenAPI path placeholders from an approved Academy client path.
pub(super) fn parameters(path: &str) -> Option<Vec<String>> {
    let mut parts = path.split('/');
    if !parts.next()?.is_empty() {
        return None;
    }
    let family = parts.next()?;
    if !matches!(family, "rest" | "functions") || parts.next()? != "v1" {
        return None;
    }
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut saw_segment = false;
    for segment in parts {
        if segment.is_empty() {
            return None;
        }
        saw_segment = true;
        if let Some(name) = segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            let mut chars = name.chars();
            let first = chars.next()?;
            if !(first.is_ascii_alphabetic() || first == '_')
                || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
                || !seen.insert(name)
            {
                return None;
            }
            result.push(name.to_owned());
        } else if !segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return None;
        }
    }
    saw_segment.then_some(result)
}
