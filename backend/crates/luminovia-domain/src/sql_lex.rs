//! PostgreSQL SQL lexical stripping for migration safety checks.

fn dollar_delimiter_len(bytes: &[u8]) -> Option<usize> {
    if bytes.first() != Some(&b'$') {
        return None;
    }
    if bytes.get(1) == Some(&b'$') {
        return Some(2);
    }
    let first = *bytes.get(1)?;
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }
    let mut pos = 2;
    while pos < bytes.len() {
        let b = bytes[pos];
        if b == b'$' {
            return Some(pos + 1);
        }
        if !(b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        pos += 1;
    }
    None
}

/// Remove SQL comments and string/quoted-identifier literals while retaining
/// executable statement tokens.
pub fn visible_sql(source: &str) -> Result<String, &'static str> {
    let bytes = source.as_bytes();
    let mut result = String::with_capacity(source.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"--") {
            match bytes[index + 2..].iter().position(|&b| b == b'\n') {
                Some(offset) => index += 2 + offset,
                None => index = bytes.len(),
            }
            result.push(' ');
        } else if bytes[index..].starts_with(b"/*") {
            let mut depth = 1usize;
            index += 2;
            while index < bytes.len() && depth > 0 {
                if bytes[index..].starts_with(b"/*") {
                    depth += 1;
                    index += 2;
                } else if bytes[index..].starts_with(b"*/") {
                    depth -= 1;
                    index += 2;
                } else {
                    let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
                    index += ch_len;
                }
            }
            if depth > 0 {
                return Err("invalid_migration_sql");
            }
            result.push(' ');
        } else if matches!(bytes[index], b'"' | b'\'') {
            let quote = bytes[index];
            let escaped = quote == b'\''
                && index > 0
                && matches!(bytes[index - 1], b'E' | b'e')
                && (index < 2 || {
                    let prev = source[..index - 1].chars().next_back();
                    prev.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
                });
            index += 1;
            let mut closed = false;
            while index < bytes.len() {
                if bytes[index] == quote {
                    if index + 1 < bytes.len() && bytes[index + 1] == quote {
                        index += 2;
                        continue;
                    }
                    index += 1;
                    closed = true;
                    break;
                }
                if bytes[index] == b'\\' && escaped {
                    if index + 1 >= bytes.len() {
                        return Err("invalid_migration_sql");
                    }
                    index += 1;
                    let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
                    index += ch_len;
                } else {
                    let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
                    index += ch_len;
                }
            }
            if !closed {
                return Err("invalid_migration_sql");
            }
            result.push(' ');
        } else if bytes[index] == b'$'
            && (index == 0 || {
                let prev = source[..index].chars().next_back();
                prev.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '$'))
            })
            && let Some(delim_len) = dollar_delimiter_len(&bytes[index..])
        {
            let delimiter = &source[index..index + delim_len];
            let search_start = index + delim_len;
            let Some(offset) = source[search_start..].find(delimiter) else {
                return Err("invalid_migration_sql");
            };
            index = search_start + offset + delim_len;
            result.push(' ');
        } else {
            let ch = source[index..]
                .chars()
                .next()
                .ok_or("invalid_migration_sql")?;
            result.push(ch);
            index += ch.len_utf8();
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_sql_strips_comments_and_all_postgres_string_forms() {
        let sql = "SELECT 'a''b', E'c\\'d', $tag$x;y$tag$, \"col\" -- cmt\n /* a /* b */ c */ ;";
        assert_eq!(visible_sql(sql).unwrap(), "SELECT  , E ,  ,    \n   ;");
    }

    #[test]
    fn visible_sql_rejects_unterminated_literals_and_comments() {
        for bad in ["/* unclosed", "'unclosed", "E'\\", "$tag$unclosed"] {
            assert_eq!(visible_sql(bad), Err("invalid_migration_sql"));
        }
    }
}
