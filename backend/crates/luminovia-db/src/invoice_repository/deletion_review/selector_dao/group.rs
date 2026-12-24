use super::{Result, key_filter};
use sea_query::Expr;

// Split only top-level alternatives. Keep subqueries intact and reject
// punctuation inside literals outside the closed vocabulary of these rules.
fn split(input: &str) -> Option<Vec<&str>> {
    let mut level = 0usize;
    let mut quoted = false;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in input.bytes().enumerate() {
        match c {
            b'\'' => quoted = !quoted,
            b'(' | b')' if quoted => return None,
            b'(' => level += 1,
            b')' => level = level.checked_sub(1)?,
            b' ' if level == 0 && !quoted && input[i..].starts_with(" or ") => {
                if i <= start || parts.len() >= super::LIMIT {
                    return None;
                }
                parts.push(input[start..i].trim());
                start = i + 4;
            }
            _ => {}
        }
    }
    if level != 0 || quoted {
        return None;
    }
    parts.push(input[start..].trim());
    Some(parts)
}

// Flatten OR-only groups with an explicit work list. Bound the depth of
// repeated wrappers and preserve every non-OR condition as one whole arm.
pub(super) fn group(input: &str, leaf: fn(&str) -> Result<Option<Expr>>) -> Result<Option<Expr>> {
    let mut pending = vec![(input.trim(), 0u8)];
    let mut filters = Vec::new();
    while let Some((part, depth)) = pending.pop() {
        if depth >= 32 || part.is_empty() {
            return Ok(None);
        }
        let Some(parts) = split(part) else {
            return Ok(None);
        };
        if parts.len() > 1 {
            if parts.len() + pending.len() + filters.len() > super::LIMIT {
                return Ok(None);
            }
            pending.extend(parts.into_iter().rev().map(|p| (p, depth + 1)));
        } else if let Some(inner) = part.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
            pending.push((inner.trim(), depth + 1));
        } else if let Some(condition) = leaf(part)? {
            filters.push(condition);
        } else {
            return Ok(None);
        }
    }
    Ok(key_filter::disjunction(filters))
}
