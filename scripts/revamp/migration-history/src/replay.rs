//! Replay an authenticated historical migration in the isolated upgrade probe.
//! This envelope check is not a SQL sandbox. Callers must verify source hashes.
use crate::journal_dao;
use migration_history::{migration_version, sha256};
use std::io::{self, Error, ErrorKind};

// These releases relied on the original CLI to open their transaction.
pub(crate) const UNWRAPPED: [(&str, &str); 5] = [
    (
        "20261123021230_job_material_archiving.sql",
        "6f818242ba0b1da6f4e001f1ca1b374940cc329c36be49564a6c0e9fe59fafd2",
    ),
    (
        "20261126205000_lms_portfolio_lifecycle.sql",
        "51ea63a26ae826ca177ed5a5c300730d11339ba8df7facf1be86429a9f7d8da5",
    ),
    (
        "20261202120839_delivery_details_for_standard_learners.sql",
        "1af2468506fe28aa26ad29b4dbac6f871fcfec71800fa01377e6201cf13be8a4",
    ),
    (
        "20261203143000_english_default_profile_locale.sql",
        "a95b69fbca6231edc433a727a25988a81d9e9e2728c22ef7b01ca041a0cef76d",
    ),
    (
        "20261203143100_exact_company_request_read.sql",
        "e7f7c2952b40bc2f9416aef07f60f4c75e24e427398a5798f5d477c4ac1e094b",
    ),
];

fn keyword<'a>(input: &'a str, expected: &str) -> Option<&'a str> {
    let (word, rest) = input.split_at_checked(expected.len())?;
    word.eq_ignore_ascii_case(expected).then_some(rest)
}

// Keep opening comments, original casing and every byte between the commands.
fn envelope(source: &str) -> Option<(&str, &str)> {
    let mut input = source.trim_start();
    while input.starts_with("--") {
        input = input.split_once('\n')?.1.trim_start();
    }
    let rest = keyword(input, "BEGIN")?;
    let mut tail = rest.trim_start();
    if tail.len() < rest.len()
        && let Some(after) = keyword(tail, "TRANSACTION")
    {
        tail = after.trim_start();
    }
    let body = tail.strip_prefix(';')?;
    let opening = &source[..source.len() - body.len()];
    let trimmed = body.trim_end();
    let (inner, closing) = trimmed.split_at_checked(trimmed.len().checked_sub("COMMIT;".len())?)?;
    if !closing.eq_ignore_ascii_case("COMMIT;")
        || inner
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace() && c != ';')
        || inner.rsplit('\n').next()?.contains("--")
    {
        return None;
    }
    Some((opening, inner))
}

pub(crate) fn render(filename: &str, source: &str, timeout: u64) -> io::Result<String> {
    if !(1..=240_000).contains(&timeout) {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "Invalid migration transaction budget.",
        ));
    }
    let version = migration_version(filename)?;
    let name = &filename[version.len() + 1..filename.len() - 4];
    if source.len() > (32 << 20)
        || source.contains('\0')
        || source.contains(&format!("$candidate_history_{version}$"))
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "Invalid migration source.",
        ));
    }
    let invalid = || {
        Error::new(
            ErrorKind::InvalidData,
            format!("Migration requires a transaction envelope: {filename}"),
        )
    };
    let (opening, body, padding) = match UNWRAPPED.iter().find(|(path, _)| *path == filename) {
        Some((_, digest)) if sha256(source.as_bytes()) == *digest => ("BEGIN;", source, "\n"),
        Some(_) => return Err(invalid()),
        None => {
            let (opening, inner) = envelope(source).ok_or_else(invalid)?;
            (opening, inner, "")
        }
    };
    let statement = timeout.min(180_000);
    let lock = journal_dao::lock();
    let record = journal_dao::insert(version, name, source);
    Ok(format!(
        "{opening}\nSET LOCAL lock_timeout = 5000;\n\
         SET LOCAL statement_timeout = {statement};\n\
         SET LOCAL transaction_timeout = {timeout};\n\
         {lock}\n{padding}{body}{padding}{record}\nCOMMIT;\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    const FILE: &str = "20261115111133_fixture.sql";

    #[test]
    fn keeps_original_bytes_and_bounds_timeouts() {
        let opening = "\r\n -- Prüfung\r\n-- $1\nBeGiN  TranSAction ;";
        let body = "\r\nSELECT '$1 $& $$';\r\n";
        let source = format!("{opening}{body}commit;\r\n");
        for (timeout, statement) in [(1, 1), (450, 450), (240_000, 180_000)] {
            let output = render(FILE, &source, timeout).unwrap();
            assert!(output.starts_with(&format!(
                "{opening}\nSET LOCAL lock_timeout = 5000;\nSET LOCAL statement_timeout = {statement};\nSET LOCAL transaction_timeout = {timeout};\n"
            )));
            let insert = journal_dao::insert("20261115111133", "fixture", &source);
            assert!(output.ends_with(&format!(
                "{}\n{body}{insert}\nCOMMIT;\n",
                journal_dao::lock()
            )));
        }
    }

    #[test]
    fn refuses_ambiguous_envelopes_names_sources_and_spent_budgets() {
        for source in [
            "",
            "BEGIN; -- COMMIT;",
            "BEGIN; RECOMMIT;",
            "BEGINTRANSACTION; COMMIT;",
            "BEGIN; COMMIT; SELECT 1;",
            "BEGIN;\0COMMIT;",
            "BEGIN; SELECT '😄';🍎",
            "BEGIN; SELECT '$candidate_history_20261115111133$'; COMMIT;",
        ] {
            assert!(render(FILE, source, 1).is_err());
        }
        let source = "BEGIN;COMMIT;";
        assert!(render(FILE, source, 1).is_ok());
        for filename in [
            "../private.sql",
            "20261115111133_foo-bar.sql",
            "20260230000000_bad.sql",
        ] {
            assert!(render(filename, source, 1).is_err());
        }
        for timeout in [0, 240_001, u64::MAX] {
            assert!(render(FILE, source, timeout).is_err());
        }
    }

    #[test]
    fn wraps_only_the_five_exact_released_sources() -> io::Result<()> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let dir = tempfile::tempdir()?;
        let dest = dir.path().join("migrations");
        migration_history::History::from_checkout(&root)?.materialize(&dest)?;
        for (filename, _) in UNWRAPPED {
            let source = std::fs::read_to_string(dest.join(filename))?;
            let result = render(filename, &source, 240_000)?;
            assert!(result.starts_with("BEGIN;\nSET LOCAL lock_timeout"));
            assert!(result.contains(&source));
            assert!(render(filename, &format!("{source}\n-- changed"), 1).is_err());
            assert!(render(FILE, &source, 1).is_err());
        }
        Ok(())
    }
}
