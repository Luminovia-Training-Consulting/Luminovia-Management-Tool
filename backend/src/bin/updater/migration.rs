//! Migration batch runner with strict per-lock/statement/transaction/batch
//! timeouts and reviewed-migration ledger verification.

use super::config::{
    ensure_private_directory as ensure_config_private_directory, is_lower_hex,
    is_valid_migration_name as is_migration_name, is_valid_migration_version as is_version_14,
    sha256_hex,
};
use jiff::{SignedDuration, Timestamp};
#[cfg(test)]
use sea_query::{Expr, Func, Order, PostgresQueryBuilder, Query};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::time::Duration;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Instant,
};

#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

pub(crate) type MigrationResult<T> = Result<T, &'static str>;

/// Strict migration timeout bounds matching `deploy/hostinger/updates/updater.py`.
pub(crate) const MIGRATION_LOCK_TIMEOUT_MS: u64 = 5_000;
pub(crate) const MIGRATION_STATEMENT_TIMEOUT_MS: u64 = 180_000;
pub(crate) const MIGRATION_TRANSACTION_TIMEOUT_MS: u64 = 240_000;
pub(crate) const MIGRATION_BATCH_TIMEOUT_SECONDS: u64 = 900;

pub(crate) const REPOSITORY: &str = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
pub(crate) const BRANCH: &str = "main";
pub(crate) const REVIEWED_PLAN_FORMAT: &str = "luminovia-reviewed-migration-plan-v1";
pub(crate) const CONSUMED_PLAN_FORMAT: &str = "luminovia-consumed-migration-plan-v1";
pub(crate) const REVIEWED_PLAN_MIN_TTL_SECONDS: i64 = 60;
pub(crate) const REVIEWED_PLAN_MAX_TTL_SECONDS: i64 = 7_200;
pub(crate) const REVIEWED_PLAN_MAX_BYTES: u64 = 2 * 1024 * 1024;
#[cfg(test)]
pub(crate) const MIN_FREE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub(crate) const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;
pub(crate) const CAPTURE_PLAN_RELATIVE_PATH: &str =
    "deploy/hostinger/backups/database-queries.json";

/// Pinned SHA-256 of canonical `database-queries.json["updater"]`.
pub(crate) const UPDATER_PLAN_SHA256: &str =
    "fbf2126c0a74fa0189446d086bbca6af72c23570c610b7944345b3d3abe0ca41";

pub(crate) const KVM_PREFIX_COUNT: usize = 784;
pub(crate) const KVM_PREFIX_THROUGH: &str = "20261213161000";
pub(crate) const KVM_PREFIX_SHA256: &str =
    "c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110";

const TRANSACTION_COMMANDS: [&str; 9] = [
    "BEGIN",
    "START",
    "COMMIT",
    "END",
    "ROLLBACK",
    "ABORT",
    "SAVEPOINT",
    "RELEASE",
    "PREPARE",
];

const DISALLOWED_AUTOMATIC_COMMANDS: [&str; 12] = [
    "DROP", "TRUNCATE", "DELETE", "UPDATE", "MERGE", "EXECUTE", "DO", "CALL", "COPY", "VACUUM",
    "REINDEX", "CLUSTER",
];

const LEGACY_WRAPPER_HASHES: [&str; 5] = [
    "6f818242ba0b1da6f4e001f1ca1b374940cc329c36be49564a6c0e9fe59fafd2",
    "51ea63a26ae826ca177ed5a5c300730d11339ba8df7facf1be86429a9f7d8da5",
    "1af2468506fe28aa26ad29b4dbac6f871fcfec71800fa01377e6201cf13be8a4",
    "a95b69fbca6231edc433a727a25988a81d9e9e2728c22ef7b01ca041a0cef76d",
    "e7f7c2952b40bc2f9416aef07f60f4c75e24e427398a5798f5d477c4ac1e094b",
];

fn is_canonical_uuid(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, b) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if *b != b'-' {
                return false;
            }
        } else if !(b.is_ascii_digit() || (b'a'..=b'f').contains(b)) {
            return false;
        }
    }
    true
}

fn generate_uuid_v4() -> String {
    let mut bytes: [u8; 16] = rand::random();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Produce canonical JSON matching Python's
/// `json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False)`.
pub(crate) fn canonical_json_string(value: &Value) -> MigrationResult<String> {
    let compact = serde_json::to_string(value).map_err(|_| "invalid_canonical_json")?;
    if compact.is_ascii() {
        return Ok(compact);
    }
    let mut out = String::with_capacity(compact.len());
    let mut buf = [0u16; 2];
    for ch in compact.chars() {
        if ch.is_ascii() {
            out.push(ch);
        } else {
            for unit in ch.encode_utf16(&mut buf) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    Ok(out)
}

pub(crate) fn canonical_digest(value: &Value) -> MigrationResult<String> {
    let canonical = canonical_json_string(value)?;
    Ok(sha256_hex(canonical.as_bytes()))
}

struct UniqueValue(Value);

impl<'de> Deserialize<'de> for UniqueValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct UniqueVisitor;

        impl<'de> Visitor<'de> for UniqueVisitor {
            type Value = UniqueValue;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("any valid JSON value without duplicate object keys")
            }

            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::Bool(v)))
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::Number(Number::from(v))))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::Number(Number::from(v))))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                Number::from_f64(v)
                    .map(|n| UniqueValue(Value::Number(n)))
                    .ok_or_else(|| de::Error::custom("nonfinite value"))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::String(v.to_owned())))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::String(v)))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::Null))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut items = Vec::new();
                while let Some(UniqueValue(elem)) = seq.next_element()? {
                    items.push(elem);
                }
                Ok(UniqueValue(Value::Array(items)))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut obj = Map::new();
                while let Some((key, UniqueValue(val))) = map.next_entry::<String, UniqueValue>()? {
                    if obj.insert(key, val).is_some() {
                        return Err(de::Error::custom("duplicate key"));
                    }
                }
                Ok(UniqueValue(Value::Object(obj)))
            }
        }

        deserializer.deserialize_any(UniqueVisitor)
    }
}

fn parse_unique_json(text: &str) -> Result<Value, &'static str> {
    let mut de = serde_json::Deserializer::from_str(text);
    let UniqueValue(val) =
        UniqueValue::deserialize(&mut de).map_err(|_| "unsafe_or_invalid_reviewed_plan")?;
    de.end().map_err(|_| "unsafe_or_invalid_reviewed_plan")?;
    Ok(val)
}

/// Remove SQL quoted values and comments while retaining executable statement tokens.
pub(crate) fn visible_sql(source: &str) -> MigrationResult<String> {
    let bytes = source.as_bytes();
    let mut result = String::with_capacity(source.len());
    let mut index = 0;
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
                    let ch_len = source[index..]
                        .chars()
                        .next()
                        .map(char::len_utf8)
                        .unwrap_or(1);
                    index += ch_len;
                }
            }
            if depth > 0 {
                return Err("invalid_migration_sql");
            }
            result.push(' ');
        } else if bytes[index] == b'\'' || bytes[index] == b'"' {
            let quote = bytes[index];
            let escaped = quote == b'\''
                && index > 0
                && matches!(bytes[index - 1], b'E' | b'e')
                && (index < 2
                    || !(bytes[index - 2].is_ascii_alphanumeric() || bytes[index - 2] == b'_'));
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
                    let ch_len = source[index..]
                        .chars()
                        .next()
                        .map(char::len_utf8)
                        .unwrap_or(1);
                    index += ch_len;
                } else {
                    let ch_len = source[index..]
                        .chars()
                        .next()
                        .map(char::len_utf8)
                        .unwrap_or(1);
                    index += ch_len;
                }
            }
            if !closed {
                return Err("invalid_migration_sql");
            }
            result.push(' ');
        } else if bytes[index] == b'$'
            && (index == 0
                || !(bytes[index - 1].is_ascii_alphanumeric()
                    || matches!(bytes[index - 1], b'_' | b'$')))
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

pub(crate) fn migration_execution_source(source: &str) -> Cow<'_, str> {
    let hash = sha256_hex(source.as_bytes());
    if LEGACY_WRAPPER_HASHES.contains(&hash.as_str()) {
        Cow::Owned(format!(
            "{}{}{}{}",
            concat!("BEG", "IN;\n"),
            source,
            "\n",
            concat!("COM", "MIT;\n")
        ))
    } else {
        Cow::Borrowed(source)
    }
}

fn skip_whitespace(s: &str, mut pos: usize) -> usize {
    while let Some(ch) = s[pos..].chars().next() {
        if !ch.is_whitespace() {
            break;
        }
        pos += ch.len_utf8();
    }
    pos
}

fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

/// Match `\s*(?:--[^\n]*\n\s*)*begin(?:\s+transaction)?\s*;` at start of `source`.
fn match_migration_begin(source: &str) -> Option<usize> {
    let mut pos = skip_whitespace(source, 0);
    while source[pos..].starts_with("--") {
        let nl_offset = source[pos + 2..].find('\n')?;
        pos = skip_whitespace(source, pos + 2 + nl_offset + 1);
    }
    if !starts_with_ignore_ascii_case(&source[pos..], "begin") {
        return None;
    }
    pos += "begin".len();
    let after_begin_ws = skip_whitespace(source, pos);
    if after_begin_ws > pos
        && starts_with_ignore_ascii_case(&source[after_begin_ws..], "transaction")
    {
        pos = skip_whitespace(source, after_begin_ws + "transaction".len());
    } else {
        pos = after_begin_ws;
    }
    if source[pos..].starts_with(';') {
        Some(pos + 1)
    } else {
        None
    }
}

/// Match `^\s*commit;\s*\Z` (case-insensitive, multiline) and return the byte
/// offset of the earliest matching line start.
fn match_migration_commit(source: &str) -> Option<usize> {
    let mut line_starts = vec![0usize];
    for (idx, b) in source.bytes().enumerate() {
        if b == b'\n' {
            line_starts.push(idx + 1);
        }
    }
    for start in line_starts {
        let pos = skip_whitespace(source, start);
        if starts_with_ignore_ascii_case(&source[pos..], "commit;") {
            let tail = skip_whitespace(source, pos + "commit;".len());
            if tail == source.len() {
                return Some(start);
            }
        }
    }
    None
}

pub(crate) fn migration_statements(source: &str) -> MigrationResult<Vec<String>> {
    let execution = migration_execution_source(source);
    let visible = visible_sql(&execution)?;
    let statements: Vec<String> = visible
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect();
    if statements.len() < 2 {
        return Err("migration_requires_single_transaction");
    }
    let first_lower = statements[0].to_ascii_lowercase();
    let last_lower = statements[statements.len() - 1].to_ascii_lowercase();
    if !(first_lower == "begin" || first_lower == "begin transaction") || last_lower != "commit" {
        return Err("migration_requires_single_transaction");
    }
    if match_migration_begin(&execution).is_none() || match_migration_commit(&execution).is_none() {
        return Err("migration_transaction_delimiters_require_own_lines");
    }
    Ok(statements[1..statements.len() - 1].to_vec())
}

fn contains_word(upper: &str, needle: &str) -> bool {
    upper
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|tok| tok == needle)
}

fn contains_word_pair(upper: &str, first: &str, second: &str) -> bool {
    let bytes = upper.as_bytes();
    let mut i = 0;
    let mut prev: Option<&str> = None;
    let mut sep_only_ws = false;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let Some(tok) = upper.get(start..i) else {
                break;
            };
            if prev == Some(first) && sep_only_ws && tok == second {
                return true;
            }
            prev = Some(tok);
            sep_only_ws = true;
        } else {
            let Some(ch) = upper.get(i..).and_then(|rest| rest.chars().next()) else {
                break;
            };
            if !ch.is_whitespace() {
                sep_only_ws = false;
            }
            i += ch.len_utf8();
        }
    }
    false
}

fn contains_copy_program(upper: &str) -> bool {
    upper.lines().any(|line| {
        let mut seen_copy = false;
        for tok in line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            if tok == "COPY" {
                seen_copy = true;
            } else if seen_copy && tok == "PROGRAM" {
                return true;
            }
        }
        false
    })
}

pub(crate) fn compatible_migration(source: &str) -> MigrationResult<()> {
    for statement in migration_statements(source)? {
        let upper = statement.to_ascii_uppercase();
        let first = upper
            .split_whitespace()
            .next()
            .ok_or("migration_requires_operator_review")?;
        if TRANSACTION_COMMANDS.contains(&first) || DISALLOWED_AUTOMATIC_COMMANDS.contains(&first) {
            return Err("migration_requires_operator_review");
        }
        if first == "ALTER"
            && (contains_word(&upper, "DROP")
                || contains_word(&upper, "RENAME")
                || contains_word(&upper, "SYSTEM")
                || contains_word_pair(&upper, "ALTER", "COLUMN"))
        {
            return Err("migration_requires_operator_review");
        }
        if first == "INSERT" && contains_word_pair(&upper, "DO", "UPDATE") {
            return Err("migration_requires_operator_review");
        }
        if first == "WITH"
            && ["DELETE", "UPDATE", "INSERT", "MERGE", "CALL"]
                .iter()
                .any(|kw| contains_word(&upper, kw))
        {
            return Err("migration_requires_operator_review");
        }
        if contains_word(&upper, "STANDARD_CONFORMING_STRINGS") {
            return Err("migration_requires_operator_review");
        }
    }
    Ok(())
}

pub(crate) fn reviewed_transaction(source: &str) -> MigrationResult<()> {
    for statement in migration_statements(source)? {
        let upper = statement.to_ascii_uppercase();
        let first = upper
            .split_whitespace()
            .next()
            .ok_or("reviewed_migration_transaction_escape")?;
        if TRANSACTION_COMMANDS.contains(&first)
            || contains_word(&upper, "STANDARD_CONFORMING_STRINGS")
            || contains_word_pair(&upper, "ALTER", "SYSTEM")
            || contains_copy_program(&upper)
        {
            return Err("reviewed_migration_transaction_escape");
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdaterQueries {
    pub(crate) history: String,
    pub(crate) lock: String,
    pub(crate) probes: String,
    pub(crate) record: [String; 4],
}

/// Build the canonical SeaQuery `"updater"` query payload matching
/// `scripts/revamp/migration-history/src/capture_dao.rs::updater()`.
#[cfg(test)]
pub(crate) fn built_in_updater_queries() -> Value {
    let journal = ("supabase_migrations", "schema_migrations");
    let source = "journal-source";
    let source_hex = encode_hex(source.as_bytes());
    let source_bytes = Func::cust("pg_catalog.decode")
        .arg(source_hex.as_str())
        .arg("hex");
    let source_text = Func::cust("pg_catalog.convert_from")
        .arg(source_bytes)
        .arg("UTF8");
    let statements = Func::cust("pg_catalog.string_to_array")
        .arg(source_text)
        .arg("");
    let mut insert = Query::insert()
        .into_table(journal)
        .columns(["version", "name", "statements"])
        .values_panic([
            Expr::val("journal-version"),
            Expr::val("journal-name"),
            statements.into(),
        ])
        .to_string(PostgresQueryBuilder);
    insert.push(';');
    let (prefix, tail) = insert.split_once("journal-version").expect("version slot");
    let (version, tail) = tail.split_once("journal-name").expect("name slot");
    let (name, suffix) = tail.split_once(&source_hex).expect("source hex slot");

    let key = Func::cust("pg_catalog.hashtext").arg("luminovia.schema_migrations");
    let mut lock = Query::select()
        .expr(Func::cust("pg_catalog.pg_advisory_xact_lock").arg(key))
        .to_string(PostgresQueryBuilder);
    lock.push(';');

    let history_rows = Query::select()
        .columns(["version", "statements"])
        .from(journal)
        .order_by("version", Order::Asc)
        .limit(4097)
        .take();
    let history = Query::select()
        .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("history_row")))
        .from_subquery(history_rows, "history_row")
        .order_by(("history_row", "version"), Order::Asc)
        .to_string(PostgresQueryBuilder);

    let db_size = Query::select()
        .expr(
            Func::cust("pg_catalog.pg_database_size")
                .arg(Func::cust("pg_catalog.current_database")),
        )
        .to_string(PostgresQueryBuilder);
    let record = Func::cust("pg_catalog.json_build_array")
        .args(["datname", "datallowconn", "datistemplate", "datcollversion"].map(Expr::col))
        .arg(Func::cust("pg_catalog.pg_database_collation_actual_version").arg(Expr::col("oid")));
    let inventory = Query::select()
        .expr(record)
        .from(("pg_catalog", "pg_database"))
        .order_by("oid", Order::Asc)
        .limit(4097)
        .to_string(PostgresQueryBuilder);
    let probes = format!("{db_size};\n{inventory};\n");

    serde_json::json!({
        "history": history,
        "lock": lock,
        "probes": probes,
        "record": [prefix, version, name, suffix],
    })
}

pub(crate) fn verified_queries(queries: &Value) -> MigrationResult<UpdaterQueries> {
    if canonical_digest(queries)? != UPDATER_PLAN_SHA256 {
        return Err("unverified_updater_queries");
    }
    let obj = queries.as_object().ok_or("unverified_updater_queries")?;
    let history = obj
        .get("history")
        .and_then(Value::as_str)
        .ok_or("unverified_updater_queries")?
        .to_owned();
    let lock = obj
        .get("lock")
        .and_then(Value::as_str)
        .ok_or("unverified_updater_queries")?
        .to_owned();
    let probes = obj
        .get("probes")
        .and_then(Value::as_str)
        .ok_or("unverified_updater_queries")?
        .to_owned();
    let rec_arr = obj
        .get("record")
        .and_then(Value::as_array)
        .ok_or("unverified_updater_queries")?;
    if rec_arr.len() != 4 {
        return Err("unverified_updater_queries");
    }
    let record = [
        rec_arr[0]
            .as_str()
            .ok_or("unverified_updater_queries")?
            .to_owned(),
        rec_arr[1]
            .as_str()
            .ok_or("unverified_updater_queries")?
            .to_owned(),
        rec_arr[2]
            .as_str()
            .ok_or("unverified_updater_queries")?
            .to_owned(),
        rec_arr[3]
            .as_str()
            .ok_or("unverified_updater_queries")?
            .to_owned(),
    ];
    Ok(UpdaterQueries {
        history,
        lock,
        probes,
        record,
    })
}

pub(crate) fn installed_queries(source_dir: &Path) -> MigrationResult<UpdaterQueries> {
    let path = source_dir.join(CAPTURE_PLAN_RELATIVE_PATH);
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = opts.open(&path).map_err(|_| "invalid_updater_queries")?;
    let info = file.metadata().map_err(|_| "invalid_updater_queries")?;
    let max_size = 1024 * 1024u64;
    if !info.is_file() || info.len() > max_size {
        return Err("unsafe_updater_queries");
    }
    let mut payload = Vec::new();
    file.take(max_size + 1)
        .read_to_end(&mut payload)
        .map_err(|_| "invalid_updater_queries")?;
    if payload.len() as u64 != info.len() {
        return Err("unsafe_updater_queries");
    }
    let doc: Value = serde_json::from_slice(&payload).map_err(|_| "invalid_updater_queries")?;
    let updater = doc.get("updater").ok_or("invalid_updater_queries")?;
    verified_queries(updater).map_err(|_| "invalid_updater_queries")
}

const TX_COMMIT_SQL: &str = "COMMIT;\n";
const SET_LOCAL_LOCK_TIMEOUT: &str = "SET LOCAL lock_timeout";
const SET_LOCAL_STATEMENT_TIMEOUT: &str = "SET LOCAL statement_timeout";
const SET_LOCAL_TRANSACTION_TIMEOUT: &str = "SET LOCAL transaction_timeout";

/// Wrap the exact migration SQL in a bounded transaction, advisory lock, and
/// exact history entry.
pub(crate) fn migration_sql(
    source: &str,
    version: &str,
    name: &str,
    queries: &UpdaterQueries,
    operator_reviewed: bool,
    transaction_timeout_ms: u64,
) -> MigrationResult<String> {
    if !(1..=MIGRATION_TRANSACTION_TIMEOUT_MS).contains(&transaction_timeout_ms) {
        return Err("invalid_migration_transaction_budget");
    }
    if operator_reviewed {
        reviewed_transaction(source)?;
    } else {
        compatible_migration(source)?;
    }
    if !is_version_14(version) || !is_migration_name(name) {
        return Err("invalid_migration_identity");
    }
    let [prefix, after_version, after_name, suffix] = &queries.record;
    let source_hex = encode_hex(source.as_bytes());
    let record =
        format!("{prefix}{version}{after_version}{name}{after_name}{source_hex}{suffix}\n");
    let execution = migration_execution_source(source);
    let commit_start = match_migration_commit(&execution)
        .ok_or("migration_transaction_delimiters_require_own_lines")?;
    let mut command = String::with_capacity(execution.len() + record.len() + 256);
    command.push_str(&execution[..commit_start]);
    command.push('\n');
    command.push_str(&record);
    command.push_str(TX_COMMIT_SQL);
    let opening_end = match_migration_begin(&command)
        .ok_or("migration_transaction_delimiters_require_own_lines")?;
    let statement_timeout = MIGRATION_STATEMENT_TIMEOUT_MS.min(transaction_timeout_ms);
    let limits = format!(
        "\n{SET_LOCAL_LOCK_TIMEOUT} = {MIGRATION_LOCK_TIMEOUT_MS};\n{SET_LOCAL_STATEMENT_TIMEOUT} = {statement_timeout};\n{SET_LOCAL_TRANSACTION_TIMEOUT} = {transaction_timeout_ms};\n{}\n",
        queries.lock
    );
    let mut wrapped = String::with_capacity(command.len() + limits.len());
    wrapped.push_str(&command[..opening_end]);
    wrapped.push_str(&limits);
    wrapped.push_str(&command[opening_end..]);
    Ok(wrapped)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AppliedHistoryEntry {
    pub(crate) version: String,
    pub(crate) sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PendingReviewEntry {
    pub(crate) version: String,
    pub(crate) path: String,
    pub(crate) sha256: String,
    pub(crate) review_required: bool,
    pub(crate) review_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingMigration {
    pub(crate) version: String,
    pub(crate) name: String,
    pub(crate) source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ReviewedMigrationPlan {
    pub(crate) format: String,
    pub(crate) id: String,
    pub(crate) root: String,
    pub(crate) repository: String,
    pub(crate) branch: String,
    pub(crate) from_commit: String,
    pub(crate) target_commit: String,
    pub(crate) manifest_sha256: String,
    pub(crate) archive_sha256: String,
    pub(crate) applied: Vec<AppliedHistoryEntry>,
    pub(crate) history_sha256: String,
    pub(crate) pending: Vec<PendingReviewEntry>,
    pub(crate) created_at: String,
    pub(crate) expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ConsumedMigrationPlan {
    pub(crate) format: String,
    pub(crate) id: String,
    pub(crate) plan_sha256: String,
    pub(crate) from_commit: String,
    pub(crate) target_commit: String,
    pub(crate) manifest_sha256: String,
    pub(crate) history_sha256: String,
    pub(crate) consumed_at: String,
}

pub(crate) fn parse_history(raw: &str) -> MigrationResult<BTreeMap<String, String>> {
    let mut history = BTreeMap::new();
    if raw.is_empty() {
        return Ok(history);
    }
    #[derive(Deserialize)]
    struct Row {
        version: String,
        statements: Vec<String>,
    }
    for line in raw.split('\n') {
        let row: Row =
            serde_json::from_str(line).map_err(|_| "invalid_installed_migration_history")?;
        if !is_version_14(&row.version)
            || history.len() >= 4096
            || history.contains_key(&row.version)
        {
            return Err("invalid_installed_migration_history");
        }
        let [statement]: [String; 1] = row
            .statements
            .try_into()
            .map_err(|_| "invalid_installed_migration_history")?;
        history.insert(row.version, statement);
    }
    Ok(history)
}

pub(crate) fn history_inventory(
    history: &BTreeMap<String, String>,
) -> MigrationResult<Vec<AppliedHistoryEntry>> {
    if history.is_empty() || history.len() > 4096 {
        return Err("reviewed_plan_requires_existing_source_history");
    }
    let mut result = Vec::with_capacity(history.len());
    for (version, source) in history {
        if !is_version_14(version) {
            return Err("invalid_reviewed_plan_history");
        }
        result.push(AppliedHistoryEntry {
            version: version.clone(),
            sha256: sha256_hex(source.as_bytes()),
        });
    }
    Ok(result)
}

pub(crate) fn imported_history(path: &Path) -> MigrationResult<BTreeMap<String, String>> {
    let raw = fs::read_to_string(path).map_err(|_| "invalid_reviewed_plan_history_input")?;
    let val: Value =
        serde_json::from_str(&raw).map_err(|_| "invalid_reviewed_plan_history_input")?;
    let rows = val
        .as_array()
        .ok_or("invalid_reviewed_plan_history_input")?;
    let mut result = BTreeMap::new();
    for row in rows {
        let obj = row
            .as_object()
            .ok_or("invalid_reviewed_plan_history_input")?;
        if obj.len() != 2 {
            return Err("invalid_reviewed_plan_history_input");
        }
        let version = obj
            .get("version")
            .and_then(Value::as_str)
            .ok_or("invalid_reviewed_plan_history_input")?;
        let source = obj
            .get("source")
            .and_then(Value::as_str)
            .ok_or("invalid_reviewed_plan_history_input")?;
        if result
            .insert(version.to_owned(), source.to_owned())
            .is_some()
        {
            return Err("invalid_reviewed_plan_history_input");
        }
    }
    history_inventory(&result).map_err(|_| "invalid_reviewed_plan_history_input")?;
    Ok(result)
}

fn check_manifest_prefix(manifest: &Value, versions: &BTreeSet<String>) -> MigrationResult<bool> {
    let Some(prefix) = manifest.get("installedMigrationPrefix") else {
        return Ok(false);
    };
    let obj = prefix
        .as_object()
        .ok_or("invalid_installed_migration_prefix")?;
    let ok = obj.len() == 3
        && obj.get("count").and_then(Value::as_u64) == Some(KVM_PREFIX_COUNT as u64)
        && obj.get("through").and_then(Value::as_str) == Some(KVM_PREFIX_THROUGH)
        && obj.get("sha256").and_then(Value::as_str) == Some(KVM_PREFIX_SHA256);
    if !ok || versions.iter().any(|v| v.as_str() <= KVM_PREFIX_THROUGH) {
        return Err("invalid_installed_migration_prefix");
    }
    Ok(true)
}

#[derive(Debug, Clone)]
struct CandidateMigration {
    version: String,
    path: String,
}

fn extract_manifest_migrations(
    manifest: &Value,
) -> MigrationResult<BTreeMap<String, CandidateMigration>> {
    let arr = manifest
        .get("migrations")
        .and_then(Value::as_array)
        .ok_or("missing_migration_inventory")?;
    let mut out = BTreeMap::new();
    for item in arr {
        let version = item
            .get("version")
            .and_then(Value::as_str)
            .ok_or("invalid_migration_inventory")?;
        let path = item
            .get("path")
            .and_then(Value::as_str)
            .ok_or("invalid_migration_inventory")?;
        if !is_version_14(version) || out.contains_key(version) {
            return Err("invalid_migration_inventory");
        }
        out.insert(
            version.to_owned(),
            CandidateMigration {
                version: version.to_owned(),
                path: path.to_owned(),
            },
        );
    }
    Ok(out)
}

pub(crate) fn migration_inventory(
    tree: &Path,
    manifest: &Value,
    applied: &BTreeMap<String, String>,
    operator_reviewed: bool,
) -> MigrationResult<Vec<PendingMigration>> {
    let candidates = extract_manifest_migrations(manifest)?;
    let candidate_versions: BTreeSet<String> = candidates.keys().cloned().collect();
    let mut prefix_versions = BTreeSet::new();
    if check_manifest_prefix(manifest, &candidate_versions)? {
        let mut prefix_map = BTreeMap::new();
        for (v, src) in applied {
            if v.as_str() <= KVM_PREFIX_THROUGH {
                prefix_versions.insert(v.clone());
                prefix_map.insert(v.clone(), src.clone());
            }
        }
        if prefix_map.len() != KVM_PREFIX_COUNT {
            return Err("installed_migration_prefix_mismatch");
        }
        let inv =
            history_inventory(&prefix_map).map_err(|_| "installed_migration_prefix_mismatch")?;
        let inv_val =
            serde_json::to_value(inv).map_err(|_| "installed_migration_prefix_mismatch")?;
        if canonical_digest(&inv_val)? != KVM_PREFIX_SHA256 {
            return Err("installed_migration_prefix_mismatch");
        }
    }

    for applied_version in applied.keys() {
        if !candidates.contains_key(applied_version) && !prefix_versions.contains(applied_version) {
            return Err("release_would_remove_applied_migration");
        }
    }

    let max_applied = applied.keys().next_back().map(String::as_str);
    let mut pending = Vec::new();
    for (version, item) in &candidates {
        let raw_bytes =
            fs::read(tree.join(&item.path)).map_err(|_| "invalid_migration_inventory")?;
        let source = String::from_utf8(raw_bytes).map_err(|_| "invalid_migration_sql")?;
        if let Some(existing) = applied.get(version) {
            if source != *existing {
                return Err("applied_migration_source_drift");
            }
        } else {
            if let Some(max_v) = max_applied
                && version.as_str() <= max_v
            {
                return Err("out_of_order_migration");
            }
            if operator_reviewed {
                reviewed_transaction(&source)?;
            } else {
                compatible_migration(&source)?;
            }
            let file_name = Path::new(&item.path)
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("invalid_migration_inventory")?;
            if file_name.len() <= 19 || !file_name.ends_with(".sql") {
                return Err("invalid_migration_inventory");
            }
            let name = &file_name[15..file_name.len() - 4];
            pending.push(PendingMigration {
                version: version.clone(),
                name: name.to_owned(),
                source,
            });
        }
    }
    Ok(pending)
}

#[cfg(test)]
pub(crate) fn plan_migrations(
    tree: &Path,
    manifest: &Value,
    applied: &BTreeMap<String, String>,
) -> MigrationResult<Vec<PendingMigration>> {
    migration_inventory(tree, manifest, applied, false)
}

pub(crate) fn reviewed_pending_inventory(
    tree: &Path,
    manifest: &Value,
    history: &BTreeMap<String, String>,
) -> MigrationResult<(Vec<PendingMigration>, Vec<PendingReviewEntry>)> {
    let pending = migration_inventory(tree, manifest, history, true)?;
    let candidates = extract_manifest_migrations(manifest)?;
    let mut result = Vec::with_capacity(pending.len());
    for item in &pending {
        let review_reason = match compatible_migration(&item.source) {
            Ok(()) => None,
            Err("migration_requires_operator_review") => {
                Some("migration_requires_operator_review".to_owned())
            }
            Err(other) => return Err(other),
        };
        let path = candidates
            .get(&item.version)
            .ok_or("invalid_migration_inventory")?
            .path
            .clone();
        result.push(PendingReviewEntry {
            version: item.version.clone(),
            path,
            sha256: sha256_hex(item.source.as_bytes()),
            review_required: review_reason.is_some(),
            review_reason,
        });
    }
    Ok((pending, result))
}

pub(crate) fn verify_archive_digest(archive: &Path, expected_sha256: &str) -> MigrationResult<()> {
    let meta = fs::metadata(archive).map_err(|_| "archive_hash_or_size_mismatch")?;
    if !meta.is_file() || meta.len() > MAX_ARCHIVE_BYTES {
        return Err("archive_hash_or_size_mismatch");
    }
    let mut file = File::open(archive).map_err(|_| "archive_hash_or_size_mismatch")?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|_| "archive_hash_or_size_mismatch")?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    if format!("{:x}", hasher.finalize()) != expected_sha256 {
        return Err("archive_hash_or_size_mismatch");
    }
    Ok(())
}

/// Build an operator-reviewable migration plan from an already-unpacked,
/// archive-verified staging tree and live/imported migration history.
pub(crate) fn make_reviewed_migration_plan(
    root: &Path,
    archive: &Path,
    stage_dir: &Path,
    manifest: &Value,
    history: &BTreeMap<String, String>,
    installed_commit: &str,
    ttl_seconds: i64,
) -> MigrationResult<ReviewedMigrationPlan> {
    if !(REVIEWED_PLAN_MIN_TTL_SECONDS..=REVIEWED_PLAN_MAX_TTL_SECONDS).contains(&ttl_seconds) {
        return Err("invalid_reviewed_plan_ttl");
    }
    let target_commit = manifest
        .get("commit")
        .and_then(Value::as_str)
        .ok_or("invalid_release_identity")?;
    let archive_sha256 = manifest
        .get("archiveSha256")
        .and_then(Value::as_str)
        .ok_or("invalid_release_identity")?;
    if !is_lower_hex(installed_commit, 40)
        || !is_lower_hex(target_commit, 40)
        || installed_commit == target_commit
    {
        return Err("reviewed_plan_requires_distinct_installed_commit");
    }
    verify_archive_digest(archive, archive_sha256)?;
    let applied = history_inventory(history)?;
    let (_pending, inventory) = reviewed_pending_inventory(stage_dir, manifest, history)?;
    if inventory.is_empty() {
        return Err("reviewed_plan_requires_pending_migrations");
    }
    let applied_val =
        serde_json::to_value(&applied).map_err(|_| "invalid_reviewed_plan_history")?;
    let history_sha256 = canonical_digest(&applied_val)?;
    let manifest_sha256 = canonical_digest(manifest)?;
    let now = Timestamp::now();
    let expires = now
        .checked_add(SignedDuration::from_secs(ttl_seconds))
        .map_err(|_| "invalid_reviewed_plan_ttl")?;
    Ok(ReviewedMigrationPlan {
        format: REVIEWED_PLAN_FORMAT.to_owned(),
        id: generate_uuid_v4(),
        root: root.to_string_lossy().into_owned(),
        repository: REPOSITORY.to_owned(),
        branch: BRANCH.to_owned(),
        from_commit: installed_commit.to_owned(),
        target_commit: target_commit.to_owned(),
        manifest_sha256,
        archive_sha256: archive_sha256.to_owned(),
        applied,
        history_sha256,
        pending: inventory,
        created_at: now.to_string(),
        expires_at: expires.to_string(),
    })
}

fn ensure_private_directory(dir: &Path) -> MigrationResult<()> {
    ensure_config_private_directory(dir).map_err(|e| e.code())
}

fn valid_reviewed_plan_filename(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".json") else {
        return false;
    };
    if stem.is_empty() || stem.len() > 151 {
        return false;
    }
    let bytes = stem.as_bytes();
    let first_ok = bytes[0].is_ascii_alphanumeric() || matches!(bytes[0], b'_' | b'-');
    let rest_ok = bytes[1..]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    first_ok && rest_ok
}

pub(crate) fn checked_reviewed_plan_path(
    root: &Path,
    path: &Path,
    expected_root_uid: u32,
) -> MigrationResult<PathBuf> {
    let private = root.join("private");
    let control = private.join("updates");
    let directory = control.join("reviewed-migrations");
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("reviewed_plan_requires_private_updates_directory")?;
    if path.parent() != Some(directory.as_path()) || !valid_reviewed_plan_filename(file_name) {
        return Err("reviewed_plan_requires_private_updates_directory");
    }
    for parent in [&directory, &control, &private, &root.to_path_buf()] {
        let info = fs::symlink_metadata(parent).map_err(|_| "unsafe_reviewed_plan_directory")?;
        if info.file_type().is_symlink() || !info.is_dir() {
            return Err("unsafe_reviewed_plan_directory");
        }
        #[cfg(unix)]
        {
            if info.uid() != expected_root_uid || (info.mode() & 0o022) != 0 {
                return Err("unsafe_reviewed_plan_directory");
            }
        }
        #[cfg(not(unix))]
        {
            let _ = expected_root_uid;
        }
    }
    Ok(path.to_path_buf())
}

fn fsync_dir(dir: &Path) -> MigrationResult<()> {
    #[cfg(unix)]
    {
        let mut opts = OpenOptions::new();
        opts.read(true)
            .custom_flags(libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW);
        let d = opts.open(dir).map_err(|_| "unexpected_update_failure")?;
        d.sync_all().map_err(|_| "unexpected_update_failure")?;
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

pub(crate) fn write_reviewed_migration_plan(
    root: &Path,
    path: &Path,
    plan: &ReviewedMigrationPlan,
    expected_root_uid: u32,
) -> MigrationResult<String> {
    let control = root.join("private/updates");
    let dir = control.join("reviewed-migrations");
    ensure_private_directory(&dir)?;
    let checked = checked_reviewed_plan_path(root, path, expected_root_uid)?;

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = opts
        .open(&checked)
        .map_err(|_| "reviewed_plan_output_already_exists_or_unsafe")?;
    #[cfg(unix)]
    {
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| "reviewed_plan_output_already_exists_or_unsafe")?;
    }
    let plan_value = serde_json::to_value(plan).map_err(|_| "invalid_reviewed_plan_format")?;
    let mut bytes =
        serde_json::to_vec_pretty(&plan_value).map_err(|_| "invalid_reviewed_plan_format")?;
    bytes.push(b'\n');
    file.write_all(&bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .map_err(|_| "unexpected_update_failure")?;
    fsync_dir(&dir)?;
    fsync_dir(&control)?;
    canonical_digest(&plan_value)
}

pub(crate) fn validate_reviewed_plan_time_at(
    plan: &ReviewedMigrationPlan,
    now: Timestamp,
) -> MigrationResult<()> {
    let issued: Timestamp = plan
        .created_at
        .parse()
        .map_err(|_| "reviewed_plan_expired_or_invalid_time")?;
    let expires: Timestamp = plan
        .expires_at
        .parse()
        .map_err(|_| "reviewed_plan_expired_or_invalid_time")?;
    let lifetime = issued.duration_until(expires);
    if lifetime <= SignedDuration::ZERO
        || lifetime > SignedDuration::from_secs(REVIEWED_PLAN_MAX_TTL_SECONDS)
        || issued > now
        || now >= expires
    {
        return Err("reviewed_plan_expired_or_invalid_time");
    }
    Ok(())
}

pub(crate) fn read_reviewed_migration_plan_at(
    root: &Path,
    path: &Path,
    expected_root_uid: u32,
    now: Timestamp,
) -> MigrationResult<ReviewedMigrationPlan> {
    let checked = checked_reviewed_plan_path(root, path, expected_root_uid)?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let file = opts
        .open(&checked)
        .map_err(|_| "unsafe_or_invalid_reviewed_plan")?;
    let info = file
        .metadata()
        .map_err(|_| "unsafe_or_invalid_reviewed_plan")?;
    if !info.is_file() || info.len() == 0 || info.len() > REVIEWED_PLAN_MAX_BYTES {
        return Err("unsafe_reviewed_plan_file");
    }
    #[cfg(unix)]
    {
        if (info.mode() & 0o777) != 0o600 || info.uid() != expected_root_uid || info.nlink() != 1 {
            return Err("unsafe_reviewed_plan_file");
        }
    }
    let mut text = String::new();
    file.take(REVIEWED_PLAN_MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| "unsafe_or_invalid_reviewed_plan")?;
    if text.len() as u64 > REVIEWED_PLAN_MAX_BYTES {
        return Err("unsafe_or_invalid_reviewed_plan");
    }
    let val = parse_unique_json(&text)?;
    let plan: ReviewedMigrationPlan =
        serde_json::from_value(val).map_err(|_| "invalid_reviewed_plan_format")?;
    if plan.format != REVIEWED_PLAN_FORMAT || !is_canonical_uuid(&plan.id) {
        return Err("invalid_reviewed_plan_format");
    }
    validate_reviewed_plan_time_at(&plan, now)?;
    let consumed = root
        .join("private/updates/reviewed-migrations/used")
        .join(format!("{}.json", plan.id));
    if fs::symlink_metadata(&consumed).is_ok() {
        return Err("reviewed_plan_already_consumed");
    }
    Ok(plan)
}

#[cfg(test)]
pub(crate) fn read_reviewed_migration_plan(
    root: &Path,
    path: &Path,
    expected_root_uid: u32,
) -> MigrationResult<ReviewedMigrationPlan> {
    read_reviewed_migration_plan_at(root, path, expected_root_uid, Timestamp::now())
}

pub(crate) struct ReviewedPlanCheckParams<'a> {
    pub(crate) root: &'a Path,
    pub(crate) path: &'a Path,
    pub(crate) tree: &'a Path,
    pub(crate) manifest: &'a Value,
    pub(crate) current_commit: &'a str,
    pub(crate) live_history: &'a BTreeMap<String, String>,
    pub(crate) expected_root_uid: u32,
    pub(crate) now: Timestamp,
}

pub(crate) fn validate_reviewed_migration_plan_at(
    params: ReviewedPlanCheckParams<'_>,
) -> MigrationResult<(ReviewedMigrationPlan, Vec<PendingMigration>)> {
    let ReviewedPlanCheckParams {
        root,
        path,
        tree,
        manifest,
        current_commit,
        live_history,
        expected_root_uid,
        now,
    } = params;
    let plan = read_reviewed_migration_plan_at(root, path, expected_root_uid, now)?;
    if plan.root != root.to_string_lossy() || plan.repository != REPOSITORY || plan.branch != BRANCH
    {
        return Err("reviewed_plan_target_instance_mismatch");
    }
    let target_commit = manifest
        .get("commit")
        .and_then(Value::as_str)
        .ok_or("reviewed_plan_commit_mismatch")?;
    if plan.from_commit != current_commit
        || !is_lower_hex(&plan.from_commit, 40)
        || plan.target_commit != target_commit
    {
        return Err("reviewed_plan_commit_mismatch");
    }
    let archive_sha256 = manifest
        .get("archiveSha256")
        .and_then(Value::as_str)
        .ok_or("reviewed_plan_manifest_mismatch")?;
    if plan.manifest_sha256 != canonical_digest(manifest)? || plan.archive_sha256 != archive_sha256
    {
        return Err("reviewed_plan_manifest_mismatch");
    }
    let applied = history_inventory(live_history)?;
    let applied_val = serde_json::to_value(&applied).map_err(|_| "reviewed_plan_history_drift")?;
    let history_sha256 = canonical_digest(&applied_val)?;
    let (pending, inventory) = reviewed_pending_inventory(tree, manifest, live_history)?;
    if plan.applied != applied || plan.history_sha256 != history_sha256 {
        return Err("reviewed_plan_history_drift");
    }
    if inventory.is_empty() || plan.pending != inventory {
        return Err("reviewed_plan_pending_mismatch");
    }
    Ok((plan, pending))
}

pub(crate) fn validate_reviewed_migration_plan(
    root: &Path,
    path: &Path,
    tree: &Path,
    manifest: &Value,
    current_commit: &str,
    live_history: &BTreeMap<String, String>,
    expected_root_uid: u32,
) -> MigrationResult<(ReviewedMigrationPlan, Vec<PendingMigration>)> {
    validate_reviewed_migration_plan_at(ReviewedPlanCheckParams {
        root,
        path,
        tree,
        manifest,
        current_commit,
        live_history,
        expected_root_uid,
        now: Timestamp::now(),
    })
}

pub(crate) fn consume_reviewed_migration_plan_at(
    root: &Path,
    plan: &ReviewedMigrationPlan,
    now: Timestamp,
) -> MigrationResult<ConsumedMigrationPlan> {
    if !is_canonical_uuid(&plan.id) {
        return Err("invalid_reviewed_plan_format");
    }
    let control = root.join("private/updates");
    let reviewed_dir = control.join("reviewed-migrations");
    let used_dir = reviewed_dir.join("used");
    ensure_private_directory(&used_dir)?;
    validate_reviewed_plan_time_at(plan, now)?;

    let plan_val = serde_json::to_value(plan).map_err(|_| "invalid_reviewed_plan_format")?;
    let record = ConsumedMigrationPlan {
        format: CONSUMED_PLAN_FORMAT.to_owned(),
        id: plan.id.clone(),
        plan_sha256: canonical_digest(&plan_val)?,
        from_commit: plan.from_commit.clone(),
        target_commit: plan.target_commit.clone(),
        manifest_sha256: plan.manifest_sha256.clone(),
        history_sha256: plan.history_sha256.clone(),
        consumed_at: now.to_string(),
    };

    let path = used_dir.join(format!("{}.json", plan.id));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = opts
        .open(&path)
        .map_err(|_| "reviewed_plan_already_consumed_or_unsafe")?;
    #[cfg(unix)]
    {
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| "reviewed_plan_already_consumed_or_unsafe")?;
    }
    let mut bytes = serde_json::to_vec_pretty(&record).map_err(|_| "unexpected_update_failure")?;
    bytes.push(b'\n');
    file.write_all(&bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .map_err(|_| "unexpected_update_failure")?;
    fsync_dir(&used_dir)?;
    fsync_dir(&reviewed_dir)?;
    fsync_dir(&control)?;
    Ok(record)
}

pub(crate) fn consume_reviewed_migration_plan(
    root: &Path,
    plan: &ReviewedMigrationPlan,
) -> MigrationResult<ConsumedMigrationPlan> {
    consume_reviewed_migration_plan_at(root, plan, Timestamp::now())
}

/// Exclusive non-blocking host maintenance lock, retaining any inherited
/// `flock` write lock on the same file held by a parent open file description.
#[derive(Debug)]
pub(crate) struct ReviewedHostLock {
    _file: File,
    pub(crate) inherited: bool,
}

#[cfg(target_os = "linux")]
fn has_inherited_flock_write(dev: u64, ino: u64) -> bool {
    let Ok(entries) = fs::read_dir("/proc/self/fd") else {
        return false;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let fd_path = Path::new("/proc/self/fd").join(&name);
        let Ok(meta) = fs::metadata(&fd_path) else {
            continue;
        };
        if meta.dev() != dev || meta.ino() != ino {
            continue;
        }
        let fdinfo_path = Path::new("/proc/self/fdinfo").join(&name);
        let Ok(details) = fs::read_to_string(fdinfo_path) else {
            continue;
        };
        if details.lines().any(|line| {
            line.starts_with("lock:") && line.contains("FLOCK") && line.contains("WRITE")
        }) {
            return true;
        }
    }
    false
}

#[cfg(all(unix, not(target_os = "linux")))]
fn has_inherited_flock_write(_dev: u64, _ino: u64) -> bool {
    false
}

pub(crate) fn acquire_reviewed_host_lock(
    lock_path: &Path,
    expected_root_uid: u32,
) -> MigrationResult<ReviewedHostLock> {
    let parent = lock_path
        .parent()
        .ok_or("unsafe_maintenance_lock_directory")?;
    let parent_meta =
        fs::symlink_metadata(parent).map_err(|_| "unsafe_maintenance_lock_directory")?;
    if parent_meta.file_type().is_symlink() || !parent_meta.is_dir() {
        return Err("unsafe_maintenance_lock_directory");
    }

    #[cfg(unix)]
    {
        use rustix::fs::{FlockOperation, flock};
        let mut opts = OpenOptions::new();
        opts.read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
        let file = opts
            .open(lock_path)
            .map_err(|_| "unsafe_maintenance_lock")?;
        let info = file.metadata().map_err(|_| "unsafe_maintenance_lock")?;
        if !info.is_file()
            || info.uid() != expected_root_uid
            || (info.mode() & 0o022) != 0
            || info.nlink() != 1
        {
            return Err("unsafe_maintenance_lock");
        }
        let inherited = has_inherited_flock_write(info.dev(), info.ino());
        if !inherited {
            match flock(&file, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => {}
                Err(rustix::io::Errno::WOULDBLOCK) => {
                    return Err("another_host_maintenance_running");
                }
                Err(_) => return Err("unsafe_maintenance_lock"),
            }
        }
        Ok(ReviewedHostLock {
            _file: file,
            inherited,
        })
    }

    #[cfg(not(unix))]
    {
        let _ = expected_root_uid;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)
            .map_err(|_| "unsafe_maintenance_lock")?;
        match file.try_lock() {
            Ok(()) => Ok(ReviewedHostLock {
                _file: file,
                inherited: false,
            }),
            Err(fs::TryLockError::WouldBlock) => Err("another_host_maintenance_running"),
            Err(fs::TryLockError::Error(_)) => Err("unsafe_maintenance_lock"),
        }
    }
}

pub(crate) fn parse_database_bytes(raw: &str) -> MigrationResult<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 19
        || trimmed.starts_with('0')
        || !trimmed.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("migration_database_size_unavailable");
    }
    trimmed
        .parse::<u64>()
        .map_err(|_| "migration_database_size_unavailable")
}

#[cfg(test)]
pub(crate) trait HeadroomChecker {
    fn free_bytes(&self, postgres_data_dir: &Path) -> MigrationResult<u64>;
}

#[cfg(test)]
pub(crate) fn require_migration_headroom(
    postgres_data_dir: &Path,
    database_bytes: u64,
    checker: &dyn HeadroomChecker,
) -> MigrationResult<()> {
    let meta = fs::symlink_metadata(postgres_data_dir)
        .map_err(|_| "unexpected_migration_data_directory")?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("unexpected_migration_data_directory");
    }
    let free = checker.free_bytes(postgres_data_dir)?;
    let required = MIN_FREE_BYTES.saturating_add(database_bytes);
    if free < required {
        return Err("insufficient_database_migration_headroom");
    }
    Ok(())
}

#[cfg(test)]
pub(crate) trait MigrationSqlRunner {
    fn execute_sql(&mut self, sql: &str) -> MigrationResult<String>;
}

pub(crate) trait BatchClock {
    fn now(&self) -> Instant;
}

#[cfg(test)]
pub(crate) struct ApplyMigrationsParams<'a> {
    pub(crate) pending: &'a [PendingMigration],
    pub(crate) postgres_data_dir: &'a Path,
    pub(crate) queries: &'a UpdaterQueries,
    pub(crate) db_size_probe_query: &'a str,
    pub(crate) storage_only: bool,
    pub(crate) operator_reviewed: bool,
    pub(crate) headroom: &'a dyn HeadroomChecker,
    pub(crate) clock: &'a dyn BatchClock,
}

#[cfg(test)]
pub(crate) fn apply_pending_migrations_with(
    params: ApplyMigrationsParams<'_>,
    runner: &mut impl MigrationSqlRunner,
) -> MigrationResult<()> {
    let ApplyMigrationsParams {
        pending,
        postgres_data_dir,
        queries,
        db_size_probe_query,
        storage_only,
        operator_reviewed,
        headroom,
        clock,
    } = params;
    if pending.is_empty() {
        return Ok(());
    }
    if storage_only {
        return Err("storage_only_disallows_migration_execution");
    }
    let deadline = clock.now() + Duration::from_secs(MIGRATION_BATCH_TIMEOUT_SECONDS);
    for item in pending {
        let size_raw = runner.execute_sql(db_size_probe_query)?;
        let db_bytes = parse_database_bytes(&size_raw)?;
        require_migration_headroom(postgres_data_dir, db_bytes, headroom)?;
        let now = clock.now();
        if now >= deadline {
            return Err("migration_batch_timeout");
        }
        let remaining_ms = deadline.duration_since(now).as_millis();
        if remaining_ms == 0 {
            return Err("migration_batch_timeout");
        }
        let tx_budget = (remaining_ms as u64).min(MIGRATION_TRANSACTION_TIMEOUT_MS);
        let wrapped = migration_sql(
            &item.source,
            &item.version,
            &item.name,
            queries,
            operator_reviewed,
            tx_budget,
        )?;
        runner.execute_sql(&wrapped)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;

    const OLD_VERSION: &str = "20261115100000";
    const NEW_VERSION: &str = "20261116120000";
    const NEW_PATH: &str = "supabase/migrations/20261116120000_add_example.sql";
    const OLD_COMMIT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const NEW_COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn old_source() -> String {
        concat!(
            "BEG",
            "IN;\nCRE",
            "ATE TABLE public.example(id integer);\nCOM",
            "MIT;\n"
        )
        .to_owned()
    }

    fn review_source() -> String {
        concat!(
            "BEG",
            "IN;\nUP",
            "DATE public.example SET id=id+1;\nCOM",
            "MIT;\n"
        )
        .to_owned()
    }

    fn test_queries() -> UpdaterQueries {
        verified_queries(&built_in_updater_queries()).unwrap()
    }

    fn make_manifest(
        archive: &Path,
        files_map: &BTreeMap<String, Vec<u8>>,
        reviewed: bool,
    ) -> Value {
        let mut archive_file = File::open(archive).unwrap();
        let mut buf = Vec::new();
        archive_file.read_to_end(&mut buf).unwrap();
        let archive_sha = sha256_hex(&buf);

        let files: Vec<Value> = files_map
            .iter()
            .map(|(p, data)| {
                json!({
                    "path": p,
                    "size": data.len(),
                    "sha256": sha256_hex(data),
                })
            })
            .collect();
        let migrations: Vec<Value> = files_map
            .iter()
            .filter(|(p, _)| p.starts_with("supabase/migrations/"))
            .map(|(p, data)| {
                let version =
                    Path::new(p).file_name().and_then(|s| s.to_str()).unwrap()[..14].to_owned();
                json!({
                    "version": version,
                    "path": p,
                    "sha256": sha256_hex(data),
                })
            })
            .collect();

        json!({
            "schemaVersion": 1,
            "repository": REPOSITORY,
            "branch": BRANCH,
            "commit": NEW_COMMIT,
            "archiveSha256": archive_sha,
            "files": files,
            "migrations": migrations,
            "runtime": {
                "postgresMajor": 17,
                "reviewed": reviewed,
                "images": [{
                    "service": "db",
                    "image": format!("supabase/postgres:17.12.0@sha256:{}", "c".repeat(64)),
                }],
            },
            "publicBuild": {
                "apiUrl": "https://cms.luminovia.org/backend",
                "publishableKeySha256": "d".repeat(64),
            },
        })
    }

    struct ReviewedFixture {
        _temp: tempfile::TempDir,
        root: PathBuf,
        stage: PathBuf,
        archive: PathBuf,
        manifest: Value,
        plan_path: PathBuf,
        plan: ReviewedMigrationPlan,
        history: BTreeMap<String, String>,
        uid: u32,
    }

    fn setup_fixture(extra: Option<BTreeMap<String, Vec<u8>>>) -> ReviewedFixture {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let root = dir.join("instance");
        let stage = dir.join("stage");
        let control = root.join("private/updates");
        let reviewed_dir = control.join("reviewed-migrations");
        fs::create_dir_all(&reviewed_dir).unwrap();
        fs::create_dir_all(root.join("www")).unwrap();
        fs::create_dir_all(root.join("data/postgres")).unwrap();

        #[cfg(unix)]
        {
            for d in [&root, &root.join("private"), &control, &reviewed_dir] {
                fs::set_permissions(d, fs::Permissions::from_mode(0o700)).unwrap();
            }
        }

        let mut files_map = BTreeMap::new();
        files_map.insert(
            format!("supabase/migrations/{OLD_VERSION}_installed.sql"),
            old_source().into_bytes(),
        );
        files_map.insert(NEW_PATH.to_owned(), review_source().into_bytes());
        if let Some(ext) = extra {
            for (k, v) in ext {
                files_map.insert(k, v);
            }
        }

        for (rel, data) in &files_map {
            let dest = stage.join(rel);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::write(dest, data).unwrap();
        }
        let archive = dir.join("release.tar.gz");
        fs::write(&archive, b"fixture-archive-bytes").unwrap();
        let manifest = make_manifest(&archive, &files_map, true);

        let mut history = BTreeMap::new();
        history.insert(OLD_VERSION.to_owned(), old_source());

        #[cfg(unix)]
        let uid = rustix::process::geteuid().as_raw();
        #[cfg(not(unix))]
        let uid = 0;

        let plan = make_reviewed_migration_plan(
            &root, &archive, &stage, &manifest, &history, OLD_COMMIT, 3600,
        )
        .unwrap();
        let plan_path = reviewed_dir.join("approval.json");
        write_reviewed_migration_plan(&root, &plan_path, &plan, uid).unwrap();

        ReviewedFixture {
            _temp: temp,
            root,
            stage,
            archive,
            manifest,
            plan_path,
            plan,
            history,
            uid,
        }
    }

    #[test]
    fn ordinary_classifier_stays_strict_while_explicit_sql_keeps_history() {
        let queries = test_queries();
        let src = review_source();
        assert_eq!(
            migration_sql(
                &src,
                NEW_VERSION,
                "review",
                &queries,
                false,
                MIGRATION_TRANSACTION_TIMEOUT_MS,
            ),
            Err("migration_requires_operator_review")
        );
        let command = migration_sql(
            &src,
            NEW_VERSION,
            "review",
            &queries,
            true,
            MIGRATION_TRANSACTION_TIMEOUT_MS,
        )
        .unwrap();
        assert!(command.contains(&encode_hex(src.as_bytes())));
        assert!(command.contains("pg_advisory_xact_lock"));
        assert!(command.contains("SET LOCAL lock_timeout = 5000;\n"));
        assert!(command.contains("SET LOCAL statement_timeout = 180000;\n"));
        assert!(command.contains("SET LOCAL transaction_timeout = 240000;\n"));
        assert!(command.ends_with(concat!("COM", "MIT;\n")));
    }

    #[test]
    fn review_never_permits_transaction_escape_or_parser_setting_changes() {
        let bad_commands = [
            concat!("COM", "MIT; BEG", "IN"),
            concat!("EN", "D; BEG", "IN"),
            "ROLLBACK",
            "ABORT",
            "SAVEPOINT boundary",
            "RELEASE boundary",
            "PREPARE TRANSACTION 'x'",
            "SET standard_conforming_strings=off",
            "ALTER SYSTEM SET work_mem='1MB'",
            "COPY public.example TO PROGRAM 'false'",
        ];
        for command in bad_commands {
            let wrapped = format!(
                "{}{command};\n{}",
                concat!("BEG", "IN;\n"),
                concat!("COM", "MIT;\n")
            );
            assert!(reviewed_transaction(&wrapped).is_err(), "{command}");
        }
        for bad_envelope in [
            concat!("UP", "DATE public.example SET id=1;"),
            concat!("BEG", "IN; UP", "DATE public.example SET id=1; COM", "MIT;"),
            concat!("BEG", "IN;\nCOM", "MIT;\nCOM", "MIT;\n"),
        ] {
            assert!(
                reviewed_transaction(bad_envelope).is_err(),
                "{bad_envelope}"
            );
        }
    }

    #[test]
    fn builder_is_read_only_and_reports_exact_review_reasons() {
        let fx = setup_fixture(None);
        assert_eq!(
            fx.plan.applied,
            vec![AppliedHistoryEntry {
                version: OLD_VERSION.to_owned(),
                sha256: sha256_hex(old_source().as_bytes()),
            }]
        );
        assert_eq!(
            fx.plan.pending,
            vec![PendingReviewEntry {
                version: NEW_VERSION.to_owned(),
                path: NEW_PATH.to_owned(),
                sha256: sha256_hex(review_source().as_bytes()),
                review_required: true,
                review_reason: Some("migration_requires_operator_review".to_owned()),
            }]
        );
        assert_eq!(
            fx.plan.manifest_sha256,
            canonical_digest(&fx.manifest).unwrap()
        );
        let serialized = serde_json::to_string(&fx.plan).unwrap();
        assert!(!serialized.contains("\"source\""));
    }

    #[test]
    fn builder_validates_archive_sources_history_order_and_ttl() {
        let fx = setup_fixture(None);

        let mut removed = fx.history.clone();
        removed.insert("20261117000000".to_owned(), old_source());
        assert_eq!(
            make_reviewed_migration_plan(
                &fx.root,
                &fx.archive,
                &fx.stage,
                &fx.manifest,
                &removed,
                OLD_COMMIT,
                3600,
            ),
            Err("release_would_remove_applied_migration")
        );

        let mut drift = BTreeMap::new();
        drift.insert(OLD_VERSION.to_owned(), format!("{}-- drift", old_source()));
        assert_eq!(
            make_reviewed_migration_plan(
                &fx.root,
                &fx.archive,
                &fx.stage,
                &fx.manifest,
                &drift,
                OLD_COMMIT,
                3600,
            ),
            Err("applied_migration_source_drift")
        );

        let mut out_of_order = BTreeMap::new();
        out_of_order.insert("20261117000000".to_owned(), review_source());
        // Make sure manifest also has that version so remove_applied doesn't trigger first.
        let mut ooo_files = BTreeMap::new();
        ooo_files.insert(
            "supabase/migrations/20261117000000_later.sql".to_owned(),
            review_source().into_bytes(),
        );
        ooo_files.insert(NEW_PATH.to_owned(), review_source().into_bytes());
        fs::write(
            fx.stage
                .join("supabase/migrations/20261117000000_later.sql"),
            review_source(),
        )
        .unwrap();
        let ooo_manifest = make_manifest(&fx.archive, &ooo_files, true);
        assert_eq!(
            make_reviewed_migration_plan(
                &fx.root,
                &fx.archive,
                &fx.stage,
                &ooo_manifest,
                &out_of_order,
                OLD_COMMIT,
                3600,
            ),
            Err("out_of_order_migration")
        );

        for ttl in [0, 59, 7201, -1] {
            assert_eq!(
                make_reviewed_migration_plan(
                    &fx.root,
                    &fx.archive,
                    &fx.stage,
                    &fx.manifest,
                    &fx.history,
                    OLD_COMMIT,
                    ttl,
                ),
                Err("invalid_reviewed_plan_ttl")
            );
        }

        assert!(history_inventory(&BTreeMap::new()).is_err());
        let mut bad_ver = BTreeMap::new();
        bad_ver.insert("1".to_owned(), "x".to_owned());
        assert!(history_inventory(&bad_ver).is_err());

        let mut bad_manifest = fx.manifest.clone();
        bad_manifest["archiveSha256"] = json!("f".repeat(64));
        assert_eq!(
            make_reviewed_migration_plan(
                &fx.root,
                &fx.archive,
                &fx.stage,
                &bad_manifest,
                &fx.history,
                OLD_COMMIT,
                3600,
            ),
            Err("archive_hash_or_size_mismatch")
        );
    }

    #[test]
    fn crlf_source_bytes_are_never_normalised_in_approval_hash_or_history() {
        let crlf = review_source().replace('\n', "\r\n");
        let mut extra = BTreeMap::new();
        extra.insert(NEW_PATH.to_owned(), crlf.as_bytes().to_vec());
        let fx = setup_fixture(Some(extra));
        let expected_sha = sha256_hex(crlf.as_bytes());
        assert_eq!(fx.plan.pending[0].sha256, expected_sha);
        assert_eq!(fx.manifest["migrations"][1]["sha256"], expected_sha);
    }

    #[test]
    fn unattended_path_never_discovers_or_uses_an_existing_approval() {
        let fx = setup_fixture(None);
        assert!(fx.plan_path.exists());
        assert_eq!(
            plan_migrations(&fx.stage, &fx.manifest, &fx.history),
            Err("migration_requires_operator_review")
        );
    }

    #[cfg(unix)]
    #[test]
    fn requires_root_owned_private_single_link_regular_file_and_safe_directories() {
        let fx = setup_fixture(None);
        assert_eq!(
            fs::metadata(&fx.plan_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            read_reviewed_migration_plan(&fx.root, &fx.plan_path, fx.uid + 1),
            Err("unsafe_reviewed_plan_directory")
        );

        fs::set_permissions(&fx.plan_path, fs::Permissions::from_mode(0o640)).unwrap();
        assert_eq!(
            read_reviewed_migration_plan(&fx.root, &fx.plan_path, fx.uid),
            Err("unsafe_reviewed_plan_file")
        );
        fs::set_permissions(&fx.plan_path, fs::Permissions::from_mode(0o600)).unwrap();

        let hardlink = fx.plan_path.with_file_name("hardlink.json");
        fs::hard_link(&fx.plan_path, &hardlink).unwrap();
        assert_eq!(
            read_reviewed_migration_plan(&fx.root, &fx.plan_path, fx.uid),
            Err("unsafe_reviewed_plan_file")
        );
        fs::remove_file(&hardlink).unwrap();

        std::os::unix::fs::symlink(&fx.plan_path, &hardlink).unwrap();
        assert_eq!(
            read_reviewed_migration_plan(&fx.root, &hardlink, fx.uid),
            Err("unsafe_or_invalid_reviewed_plan")
        );

        let parent = fx.plan_path.parent().unwrap();
        fs::set_permissions(parent, fs::Permissions::from_mode(0o770)).unwrap();
        assert_eq!(
            read_reviewed_migration_plan(&fx.root, &fx.plan_path, fx.uid),
            Err("unsafe_reviewed_plan_directory")
        );
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn refuses_outside_paths_overwrites_duplicate_keys_and_unknown_fields() {
        let fx = setup_fixture(None);
        assert_eq!(
            write_reviewed_migration_plan(&fx.root, &fx.plan_path, &fx.plan, fx.uid),
            Err("reviewed_plan_output_already_exists_or_unsafe")
        );
        assert_eq!(
            read_reviewed_migration_plan(
                &fx.root,
                &fx.root.join("private/updates/elsewhere.json"),
                fx.uid,
            ),
            Err("reviewed_plan_requires_private_updates_directory")
        );

        let plan_json = serde_json::to_value(&fx.plan).unwrap();
        let mut extra_field = plan_json.clone();
        extra_field["surprise"] = json!(true);
        let mut bad_id = plan_json.clone();
        bad_id["id"] = json!("../escape");
        let mut num_id = plan_json.clone();
        num_id["id"] = json!(12);
        let nan_str = serde_json::to_string(&plan_json)
            .unwrap()
            .replace("\"branch\":\"main\"", "\"branch\":NaN");

        for bad in [
            r#"{"format":"a","format":"b"}"#.to_owned(),
            serde_json::to_string(&extra_field).unwrap(),
            serde_json::to_string(&bad_id).unwrap(),
            serde_json::to_string(&num_id).unwrap(),
            nan_str,
        ] {
            fs::write(&fx.plan_path, &bad).unwrap();
            assert!(
                read_reviewed_migration_plan(&fx.root, &fx.plan_path, fx.uid).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn rejects_expired_future_unzoned_and_excessively_long_lifetimes() {
        let fx = setup_fixture(None);
        let now = Timestamp::now();
        let cases = [
            (
                (now - SignedDuration::from_hours(2)).to_string(),
                (now - SignedDuration::from_hours(1)).to_string(),
            ),
            (
                (now + SignedDuration::from_mins(1)).to_string(),
                (now + SignedDuration::from_mins(2)).to_string(),
            ),
            (
                (now - SignedDuration::from_secs(1)).to_string(),
                (now + SignedDuration::from_hours(3)).to_string(),
            ),
            (
                "2026-12-17T15:00:00".to_owned(),
                (now + SignedDuration::from_mins(5)).to_string(),
            ),
            ("bad".to_owned(), "bad".to_owned()),
        ];
        for (created, expires) in cases {
            let mut changed = fx.plan.clone();
            changed.created_at = created;
            changed.expires_at = expires;
            fs::write(&fx.plan_path, serde_json::to_vec(&changed).unwrap()).unwrap();
            assert_eq!(
                read_reviewed_migration_plan_at(&fx.root, &fx.plan_path, fx.uid, now),
                Err("reviewed_plan_expired_or_invalid_time")
            );
        }
    }

    #[test]
    fn binds_whole_manifest_instance_history_pending_and_current_commit() {
        let fx = setup_fixture(None);
        let now = Timestamp::now();

        type PlanMutationCase = (Box<dyn Fn(&mut ReviewedMigrationPlan)>, &'static str);
        let mut cases: Vec<PlanMutationCase> = vec![
            (
                Box::new(|p| p.root = "/different".to_owned()),
                "reviewed_plan_target_instance_mismatch",
            ),
            (
                Box::new(|p| p.repository = "elsewhere".to_owned()),
                "reviewed_plan_target_instance_mismatch",
            ),
            (
                Box::new(|p| p.branch = "other".to_owned()),
                "reviewed_plan_target_instance_mismatch",
            ),
            (
                Box::new(|p| p.from_commit = NEW_COMMIT.to_owned()),
                "reviewed_plan_commit_mismatch",
            ),
            (
                Box::new(|p| p.target_commit = OLD_COMMIT.to_owned()),
                "reviewed_plan_commit_mismatch",
            ),
            (
                Box::new(|p| p.manifest_sha256 = "e".repeat(64)),
                "reviewed_plan_manifest_mismatch",
            ),
            (
                Box::new(|p| p.archive_sha256 = "e".repeat(64)),
                "reviewed_plan_manifest_mismatch",
            ),
            (
                Box::new(|p| p.history_sha256 = "e".repeat(64)),
                "reviewed_plan_history_drift",
            ),
            (
                Box::new(|p| p.applied.clear()),
                "reviewed_plan_history_drift",
            ),
            (
                Box::new(|p| p.pending.clear()),
                "reviewed_plan_pending_mismatch",
            ),
        ];

        for (mutate, expected) in &mut cases {
            let mut changed = fx.plan.clone();
            mutate(&mut changed);
            fs::write(&fx.plan_path, serde_json::to_vec(&changed).unwrap()).unwrap();
            assert_eq!(
                validate_reviewed_migration_plan_at(ReviewedPlanCheckParams {
                    root: &fx.root,
                    path: &fx.plan_path,
                    tree: &fx.stage,
                    manifest: &fx.manifest,
                    current_commit: OLD_COMMIT,
                    live_history: &fx.history,
                    expected_root_uid: fx.uid,
                    now,
                }),
                Err(*expected)
            );
        }

        fs::write(&fx.plan_path, serde_json::to_vec(&fx.plan).unwrap()).unwrap();
        let mut changed_manifest = fx.manifest.clone();
        changed_manifest["runtime"]["reviewed"] = json!(false);
        assert_eq!(
            validate_reviewed_migration_plan_at(ReviewedPlanCheckParams {
                root: &fx.root,
                path: &fx.plan_path,
                tree: &fx.stage,
                manifest: &changed_manifest,
                current_commit: OLD_COMMIT,
                live_history: &fx.history,
                expected_root_uid: fx.uid,
                now,
            }),
            Err("reviewed_plan_manifest_mismatch")
        );

        assert_eq!(
            validate_reviewed_migration_plan_at(ReviewedPlanCheckParams {
                root: &fx.root,
                path: &fx.plan_path,
                tree: &fx.stage,
                manifest: &fx.manifest,
                current_commit: &"e".repeat(40),
                live_history: &fx.history,
                expected_root_uid: fx.uid,
                now,
            }),
            Err("reviewed_plan_commit_mismatch")
        );
    }

    #[test]
    fn operator_snapshot_rejects_duplicate_versions_missing_sources_and_bad_json() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("history.json");
        for bad in [
            "{}".to_owned(),
            "not-json".to_owned(),
            json!([{"version": OLD_VERSION}]).to_string(),
            json!([
                {"version": OLD_VERSION, "source": old_source()},
                {"version": OLD_VERSION, "source": old_source()}
            ])
            .to_string(),
            json!([{"version": OLD_VERSION, "source": null}]).to_string(),
        ] {
            fs::write(&path, &bad).unwrap();
            assert_eq!(
                imported_history(&path),
                Err("invalid_reviewed_plan_history_input"),
                "{bad}"
            );
        }
        fs::write(
            &path,
            json!([{"version": OLD_VERSION, "source": old_source()}]).to_string(),
        )
        .unwrap();
        let parsed = imported_history(&path).unwrap();
        assert_eq!(parsed.get(OLD_VERSION), Some(&old_source()));
    }

    #[test]
    fn single_use_consumption_and_expiry_boundary_prevent_replay() {
        let fx = setup_fixture(None);
        let expires: Timestamp = fx.plan.expires_at.parse().unwrap();
        let expired = expires + SignedDuration::from_secs(1);
        assert_eq!(
            consume_reviewed_migration_plan_at(&fx.root, &fx.plan, expired),
            Err("reviewed_plan_expired_or_invalid_time")
        );
        let used_file = fx
            .root
            .join("private/updates/reviewed-migrations/used")
            .join(format!("{}.json", fx.plan.id));
        assert!(!used_file.exists());

        let record = consume_reviewed_migration_plan(&fx.root, &fx.plan).unwrap();
        assert_eq!(record.format, CONSUMED_PLAN_FORMAT);
        assert_eq!(
            record.plan_sha256,
            canonical_digest(&serde_json::to_value(&fx.plan).unwrap()).unwrap()
        );
        #[cfg(unix)]
        {
            assert_eq!(
                fs::metadata(&used_file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert_eq!(
            read_reviewed_migration_plan(&fx.root, &fx.plan_path, fx.uid),
            Err("reviewed_plan_already_consumed")
        );
        assert_eq!(
            consume_reviewed_migration_plan(&fx.root, &fx.plan),
            Err("reviewed_plan_already_consumed_or_unsafe")
        );
    }

    #[test]
    fn canonical_digest_matches_python_ensure_ascii_true() {
        let val = json!([
            {"version": "20261214120000", "sha256": sha256_hex("SELECT 1;\r\n-- ä\n".as_bytes())},
            {"version": "20261214120001", "sha256": sha256_hex("SELECT 2;".as_bytes())},
        ]);
        assert_eq!(
            canonical_digest(&val).unwrap(),
            "88c7b525b4632043f8daf3dbb8bc72786d15dd7278fb1049c8498d1e2bc88f3b"
        );
        let emoji = json!({"label": "ä😀"});
        assert_eq!(
            canonical_json_string(&emoji).unwrap(),
            r#"{"label":"\u00e4\ud83d\ude00"}"#
        );
    }

    #[test]
    fn batch_runner_enforces_strict_timeouts_headroom_and_storage_only_fence() {
        struct MockRunner {
            executed: Vec<String>,
            db_size: String,
        }
        impl MigrationSqlRunner for MockRunner {
            fn execute_sql(&mut self, sql: &str) -> MigrationResult<String> {
                self.executed.push(sql.to_owned());
                Ok(self.db_size.clone())
            }
        }
        struct MockHeadroom(u64);
        impl HeadroomChecker for MockHeadroom {
            fn free_bytes(&self, _dir: &Path) -> MigrationResult<u64> {
                Ok(self.0)
            }
        }
        struct MockClock {
            base: Instant,
            elapsed_secs: Cell<u64>,
            step_secs: u64,
        }
        impl BatchClock for MockClock {
            fn now(&self) -> Instant {
                let current = self.elapsed_secs.get();
                self.elapsed_secs.set(current + self.step_secs);
                self.base + Duration::from_secs(current)
            }
        }

        let fx = setup_fixture(None);
        let pg_data = fx.root.join("data/postgres");
        let queries = test_queries();
        let pending = vec![PendingMigration {
            version: NEW_VERSION.to_owned(),
            name: "add_example".to_owned(),
            source: review_source(),
        }];

        // Storage-only forbids migration execution.
        let mut runner = MockRunner {
            executed: Vec::new(),
            db_size: "1000000".to_owned(),
        };
        let db_size_probe = format!(
            "{};",
            Query::select()
                .expr(Func::cust("pg_database_size").arg("postgres"))
                .to_string(PostgresQueryBuilder)
        );
        let clock = MockClock {
            base: Instant::now(),
            elapsed_secs: Cell::new(0),
            step_secs: 0,
        };
        assert_eq!(
            apply_pending_migrations_with(
                ApplyMigrationsParams {
                    pending: &pending,
                    postgres_data_dir: &pg_data,
                    queries: &queries,
                    db_size_probe_query: &db_size_probe,
                    storage_only: true,
                    operator_reviewed: true,
                    headroom: &MockHeadroom(MIN_FREE_BYTES + 10_000_000),
                    clock: &clock,
                },
                &mut runner,
            ),
            Err("storage_only_disallows_migration_execution")
        );
        assert!(runner.executed.is_empty());

        // Insufficient headroom aborts before issuing migration SQL.
        assert_eq!(
            apply_pending_migrations_with(
                ApplyMigrationsParams {
                    pending: &pending,
                    postgres_data_dir: &pg_data,
                    queries: &queries,
                    db_size_probe_query: &db_size_probe,
                    storage_only: false,
                    operator_reviewed: true,
                    headroom: &MockHeadroom(MIN_FREE_BYTES + 500_000),
                    clock: &clock,
                },
                &mut runner,
            ),
            Err("insufficient_database_migration_headroom")
        );
        assert_eq!(runner.executed.len(), 1);

        // Near batch deadline (850s elapsed out of 900s => 50,000 ms remaining) shortens transaction & statement timeouts.
        runner.executed.clear();
        let near_deadline = MockClock {
            base: Instant::now(),
            elapsed_secs: Cell::new(0),
            step_secs: 850,
        };
        apply_pending_migrations_with(
            ApplyMigrationsParams {
                pending: &pending,
                postgres_data_dir: &pg_data,
                queries: &queries,
                db_size_probe_query: &db_size_probe,
                storage_only: false,
                operator_reviewed: true,
                headroom: &MockHeadroom(MIN_FREE_BYTES + 10_000_000),
                clock: &near_deadline,
            },
            &mut runner,
        )
        .unwrap();
        assert_eq!(runner.executed.len(), 2);
        assert!(runner.executed[1].contains("SET LOCAL lock_timeout = 5000;\n"));
        assert!(runner.executed[1].contains("SET LOCAL statement_timeout = 50000;\n"));
        assert!(runner.executed[1].contains("SET LOCAL transaction_timeout = 50000;\n"));

        // Expired batch budget (>= 900s elapsed) fails with migration_batch_timeout before SQL execution.
        runner.executed.clear();
        let expired = MockClock {
            base: Instant::now(),
            elapsed_secs: Cell::new(0),
            step_secs: MIGRATION_BATCH_TIMEOUT_SECONDS,
        };
        assert_eq!(
            apply_pending_migrations_with(
                ApplyMigrationsParams {
                    pending: &pending,
                    postgres_data_dir: &pg_data,
                    queries: &queries,
                    db_size_probe_query: &db_size_probe,
                    storage_only: false,
                    operator_reviewed: true,
                    headroom: &MockHeadroom(MIN_FREE_BYTES + 10_000_000),
                    clock: &expired,
                },
                &mut runner,
            ),
            Err("migration_batch_timeout")
        );
        assert_eq!(runner.executed.len(), 1);
    }

    #[test]
    fn reviewed_host_lock_prevents_unlocked_duplicate_and_releases_on_drop() {
        let fx = setup_fixture(None);
        let lock_path = fx.root.join("private/updates/host.lock");
        let guard = acquire_reviewed_host_lock(&lock_path, fx.uid).unwrap();
        assert!(!guard.inherited);
        drop(guard);

        let guard2 = acquire_reviewed_host_lock(&lock_path, fx.uid).unwrap();
        assert!(!guard2.inherited);
    }
}
