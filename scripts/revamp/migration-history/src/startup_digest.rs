//! Preserve the startup marker used by the local runtime and staged checkout.
use migration_history::History;
use sha2::{Digest, Sha256};
use std::{io, path::Path};

fn js_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'..='\u{000d}' | ' ' | '\u{00a0}' | '\u{1680}' |
        '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' |
        '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

fn has_sql(mut source: &str) -> bool {
    // Keep the original two-pass, non-nested regex semantics. Comments
    // are removed only to detect unfinished files, never from the digest.
    let mut visible = String::new();
    while let Some((before, comment)) = source.split_once("/*") {
        let Some((_, rest)) = comment.split_once("*/") else {
            break;
        };
        visible.push_str(before);
        source = rest;
    }
    visible.push_str(source);
    visible.split('\n').any(|line| {
        let text = line.split_once("--").map_or(line, |(text, _)| text);
        !text.trim_matches(js_whitespace).is_empty()
    })
}

fn empty(name: &str) -> io::Error {
    io::Error::other(format!(
        "Migration {name} is empty. Complete it before starting."
    ))
}

pub(crate) fn digest(root: &Path) -> io::Result<String> {
    let history = History::startup_sources(root)?;
    let mut digest = Sha256::new();
    for (name, source) in history.academy_sources() {
        if !has_sql(source) {
            return Err(empty(name));
        }
        digest.update(name.as_bytes());
        digest.update(source.as_bytes());
    }
    Ok(migration_history::hex_lower(&digest.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    const FIRST: &str = "20261115000000_test.sql";
    const SECOND: &str = "20261115000001_second.sql";

    #[test]
    fn hashes_sorted_filenames_and_verbatim_source_bytes() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("supabase/migrations");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join(SECOND), "-- Kör\nselect 2;").unwrap();
        fs::write(directory.join(FIRST), "begin; select 1; commit;").unwrap();
        assert_eq!(
            digest(root.path()).unwrap(),
            "8798d62001a1b6962661c4fd87d18884a491e17a0aa0459874dbf84108b41c68"
        );
    }

    #[test]
    fn comment_only_and_blank_sources_keep_the_startup_error() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("supabase/migrations");
        fs::create_dir_all(&directory).unwrap();
        assert_eq!(
            digest(root.path()).unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        for source in [
            "-- unfinished\n/* still no SQL */",
            " \n\t",
            "\u{feff}/* comment */",
        ] {
            fs::write(directory.join(FIRST), source).unwrap();
            assert_eq!(
                digest(root.path()).unwrap_err().to_string(),
                empty(FIRST).to_string()
            );
        }
        assert!(has_sql("select '/* no SQL here */';\n"));
        assert!(has_sql("/* unterminated"));
    }
}
