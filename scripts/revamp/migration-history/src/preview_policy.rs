//! Classify the exact SQL used by the preview policy.
use crate::replay::UNWRAPPED;

const INVALID_SQL: &str = "invalid_migration_sql";
const SINGLE_TRANSACTION: &str = "migration_requires_single_transaction";
const DELIMITERS: &str = "migration_transaction_delimiters_require_own_lines";
const REVIEW: &str = "migration_requires_operator_review";

fn word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn space(character: char) -> bool {
    character.is_whitespace() || matches!(character, '\u{001c}'..='\u{001f}')
}

fn dollar_delimiter(text: &str) -> Option<&str> {
    let end = text[1..].find('$')? + 1;
    let mut tag = text[1..end].bytes();
    if let Some(first) = tag.next()
        && (!(first.is_ascii_alphabetic() || first == b'_')
            || !tag.all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    {
        return None;
    }
    Some(&text[..=end])
}

fn visible_sql(source: &str) -> Result<String, &'static str> {
    let bytes = source.as_bytes();
    let mut index = 0;
    let mut visible = String::with_capacity(source.len());
    while index < bytes.len() {
        let rest = &source[index..];
        if rest.starts_with("--") {
            index += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with("/*") {
            let mut depth = 1;
            index += 2;
            while depth != 0 && index < bytes.len() {
                if bytes[index..].starts_with(b"/*") {
                    depth += 1;
                    index += 2;
                } else if bytes[index..].starts_with(b"*/") {
                    depth -= 1;
                    index += 2;
                } else {
                    index += 1;
                }
            }
            if depth != 0 {
                return Err(INVALID_SQL);
            }
        } else if matches!(bytes[index], b'\'' | b'"') {
            let quote = bytes[index];
            let escaped = quote == b'\''
                && matches!(bytes.get(index.wrapping_sub(1)), Some(b'E' | b'e'))
                && !source[..index - 1].chars().next_back().is_some_and(word);
            index += 1;
            loop {
                match bytes.get(index) {
                    None => return Err(INVALID_SQL),
                    Some(&byte) if byte == quote => {
                        index += 1;
                        if bytes.get(index) != Some(&quote) {
                            break;
                        }
                        index += 1;
                    }
                    Some(b'\\') if escaped => index += 2,
                    _ => index += 1,
                }
            }
        } else if rest.starts_with('$')
            && !source[..index]
                .chars()
                .next_back()
                .is_some_and(|c| word(c) || c == '$')
            && let Some(delimiter) = dollar_delimiter(rest)
        {
            let content = &rest[delimiter.len()..];
            let closing = content.find(delimiter).ok_or(INVALID_SQL)?;
            index += 2 * delimiter.len() + closing;
        } else {
            let Some(character) = rest.chars().next() else {
                break;
            };
            visible.push(character);
            index += character.len_utf8();
            continue;
        }
        visible.push(' ');
    }
    Ok(visible)
}

fn delimiters(source: &str) -> bool {
    let mut first = source.trim_start_matches(space);
    while first.starts_with("--") {
        let Some((_, rest)) = first.split_once('\n') else {
            return false;
        };
        first = rest.trim_start_matches(space);
    }
    let Some((opening, _)) = first.split_once(';') else {
        return false;
    };
    let mut words = opening.split(space).filter(|word| !word.is_empty());
    let begin = words
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("begin"));
    let transaction = words
        .next()
        .is_none_or(|word| word.eq_ignore_ascii_case("transaction"));
    begin
        && transaction
        && words.next().is_none()
        && source
            .trim_end_matches(space)
            .rsplit('\n')
            .next()
            .is_some_and(|line| {
                line.trim_start_matches(space)
                    .eq_ignore_ascii_case("commit;")
            })
}

fn word_at(text: &str, keyword: &str, offset: usize) -> bool {
    !text[..offset].chars().next_back().is_some_and(word)
        && !text[offset + keyword.len()..]
            .chars()
            .next()
            .is_some_and(word)
}

fn contains_word(text: &str, keyword: &str) -> bool {
    text.match_indices(keyword)
        .any(|(offset, _)| word_at(text, keyword, offset))
}

fn adjacent_words(text: &str, first: &str, second: &str) -> bool {
    text.match_indices(first).any(|(offset, _)| {
        if !word_at(text, first, offset) {
            return false;
        }
        let tail = &text[offset + first.len()..];
        let trimmed = tail.trim_start_matches(space);
        trimmed.len() < tail.len() && trimmed.starts_with(second) && word_at(trimmed, second, 0)
    })
}

fn needs_review(statement: &str) -> bool {
    let upper = statement.to_uppercase();
    let first = upper
        .split(space)
        .find(|word| !word.is_empty())
        .unwrap_or_default();
    matches!(
        first,
        "BEGIN"
            | "START"
            | "COMMIT"
            | "END"
            | "ROLLBACK"
            | "ABORT"
            | "SAVEPOINT"
            | "RELEASE"
            | "PREPARE"
            | "DROP"
            | "TRUNCATE"
            | "DELETE"
            | "UPDATE"
            | "MERGE"
            | "EXECUTE"
            | "DO"
            | "CALL"
            | "COPY"
            | "VACUUM"
            | "REINDEX"
            | "CLUSTER"
    ) || contains_word(&upper, "STANDARD_CONFORMING_STRINGS")
        || (first == "ALTER"
            && (["DROP", "RENAME", "SYSTEM"]
                .iter()
                .any(|keyword| contains_word(&upper, keyword))
                || adjacent_words(&upper, "ALTER", "COLUMN")))
        || (first == "INSERT" && adjacent_words(&upper, "DO", "UPDATE"))
        || (first == "WITH"
            && ["DELETE", "UPDATE", "INSERT", "MERGE", "CALL"]
                .iter()
                .any(|keyword| contains_word(&upper, keyword)))
}

pub(crate) fn review(source: &str, sha256: &str) -> Option<&'static str> {
    let wrapped;
    let source = if UNWRAPPED.iter().any(|(_, hash)| *hash == sha256)
        && migration_history::sha256(source.as_bytes()) == sha256
    {
        wrapped = format!("BEGIN;\n{source}\nCOMMIT;\n");
        &wrapped
    } else {
        source
    };
    let visible = match visible_sql(source) {
        Ok(sql) => sql,
        Err(reason) => return Some(reason),
    };
    let mut statements = visible
        .split(';')
        .map(|part| part.trim_matches(space))
        .filter(|part| !part.is_empty());
    let first = statements.next().unwrap_or_default();
    let last = statements.next_back().unwrap_or_default();
    if !(first.eq_ignore_ascii_case("begin") || first.eq_ignore_ascii_case("begin transaction"))
        || !last.eq_ignore_ascii_case("commit")
    {
        return Some(SINGLE_TRANSACTION);
    }
    if !delimiters(source) {
        return Some(DELIMITERS);
    }
    statements.any(needs_review).then_some(REVIEW)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archived_policy_matches_the_reviewed_updater_classifications() {
        use migration_history::{History, sha256};
        use std::{fmt::Write as _, path::Path};
        let archive =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../supabase/migration-history.gz");
        let history = History::checkout_prefix(&archive).unwrap();
        let mut outcomes = String::new();
        for (name, source) in history.academy_sources() {
            let reason = review(source, &sha256(source.as_bytes())).unwrap_or("ok");
            writeln!(outcomes, "{name}\t{reason}").unwrap();
        }
        // Digest of filename + tab + Python compatible_migration result + LF
        // for every original source in the authenticated d9d0bed6 prefix.
        assert_eq!(
            sha256(outcomes.as_bytes()),
            "7603561240282a76be6093871b8e4fe539f2e1ab1b65da406736fbb55559abb9"
        );
    }

    #[test]
    fn checks_the_envelope_and_masks_only_quoted_or_commented_text() {
        assert_eq!(
            review(
                "-- opening\nBEGIN TRANSACTION;\nCREATE TABLE t(id integer);\nCOMMIT;\n",
                ""
            ),
            None
        );
        assert_eq!(review("BEGIN; SELECT 1; COMMIT;", ""), Some(DELIMITERS));
        assert_eq!(review("SELECT 1;", ""), Some(SINGLE_TRANSACTION));
        assert_eq!(
            review("BEGIN;\n/* missing\nCOMMIT;\n", ""),
            Some(INVALID_SQL)
        );
        assert_eq!(
            review(
                "BEGIN;\nSELECT 'UPDATE', $$DO; DROP$$; /* DROP /* UPDATE */ */\nCOMMIT;\n",
                ""
            ),
            None
        );
        assert_eq!(
            review("BEGIN;\nSELECT sample$$;\nDROP TABLE t;\nCOMMIT;\n", ""),
            Some(REVIEW)
        );
        assert_eq!(
            review("SELECT 1;", UNWRAPPED[0].1),
            Some(SINGLE_TRANSACTION)
        );
    }

    #[test]
    fn rejects_each_review_trigger_without_matching_keyword_prefixes() {
        for statement in [
            "DROP TABLE t",
            "ROLLBACK",
            "ALTER TABLE t RENAME TO u",
            "ALTER TABLE t ALTER /* comment */ COLUMN c DROP DEFAULT",
            "INSERT INTO t VALUES (1) ON CONFLICT DO\nUPDATE SET id = 2",
            "WITH a AS (DELETE FROM t RETURNING id) SELECT * FROM a",
            "SET standard_conforming_strings=off",
        ] {
            assert_eq!(
                review(&format!("BEGIN;\n{statement};\nCOMMIT;\n"), ""),
                Some(REVIEW),
                "{statement}"
            );
        }
        assert_eq!(
            review(
                "BEGIN;\nALTER TABLE t ADD COLUMN renamed text;\nINSERT INTO t VALUES ('DO UPDATE');\nCOMMIT;\n",
                ""
            ),
            None
        );
    }
}
