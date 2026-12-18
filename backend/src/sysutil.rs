//! Shared host-system helpers for UTC timestamps, symlink-safe path checks,
//! and strict `KEY=VALUE` environment file parsing.

use std::{collections::BTreeMap, fmt, fs, path::Path};

/// Format a UTC timestamp as an ISO-8601 string.
#[cfg(feature = "finance-db")]
pub fn timestamp_utc_iso(now: jiff::Timestamp) -> String {
    now.to_string()
}

/// Return the current UTC timestamp formatted as an ISO-8601 string.
#[cfg(feature = "finance-db")]
pub fn now_utc_iso() -> String {
    timestamp_utc_iso(jiff::Timestamp::now())
}

/// Check that every existing ancestor directory of `path` is not a symlink.
pub fn has_no_symlink_ancestors(path: &Path) -> bool {
    for ancestor in path.ancestors().skip(1) {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if !meta.file_type().is_symlink() => {}
            _ => return false,
        }
    }
    true
}

/// Error returned when reading or parsing a strict `KEY=VALUE` environment file fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvParseError {
    /// The file could not be read, or a line contains invalid syntax, key, or control bytes.
    InvalidPrivateEnvironment,
    /// A key matching a caller-specified unique prefix appeared more than once.
    DuplicateNativeSetting,
}

impl EnvParseError {
    /// Return the canonical machine-readable error code for this failure.
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidPrivateEnvironment => "invalid_private_environment",
            Self::DuplicateNativeSetting => "duplicate_native_setting",
        }
    }
}

impl fmt::Display for EnvParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for EnvParseError {}

fn is_valid_env_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_uppercase()
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Parse simple `KEY=VALUE` assignments as data without evaluating shell expressions.
pub fn parse_environment(
    raw: &str,
    unique_prefixes: &[&str],
) -> Result<BTreeMap<String, String>, EnvParseError> {
    let mut result = BTreeMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, raw_value)) = trimmed.split_once('=') else {
            return Err(EnvParseError::InvalidPrivateEnvironment);
        };
        if !is_valid_env_key(key) {
            return Err(EnvParseError::InvalidPrivateEnvironment);
        }
        if result.contains_key(key) && unique_prefixes.iter().any(|prefix| key.starts_with(prefix))
        {
            return Err(EnvParseError::DuplicateNativeSetting);
        }
        let value_bytes = raw_value.as_bytes();
        let unquoted = if value_bytes.len() >= 2
            && value_bytes[0] == value_bytes[value_bytes.len() - 1]
            && matches!(value_bytes[0], b'"' | b'\'')
        {
            &raw_value[1..raw_value.len() - 1]
        } else {
            raw_value
        };
        if unquoted.bytes().any(|b| b < 32) {
            return Err(EnvParseError::InvalidPrivateEnvironment);
        }
        result.insert(key.to_owned(), unquoted.to_owned());
    }
    Ok(result)
}

/// Read and parse simple `KEY=VALUE` environment assignments as data without shell expansion.
pub fn read_environment(
    path: &Path,
    unique_prefixes: &[&str],
) -> Result<BTreeMap<String, String>, EnvParseError> {
    let raw = fs::read_to_string(path).map_err(|_| EnvParseError::InvalidPrivateEnvironment)?;
    parse_environment(&raw, unique_prefixes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "luminovia-sysutil-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(feature = "finance-db")]
    #[test]
    fn utc_iso_formats_timestamp_with_z_suffix() {
        let fixed = jiff::Timestamp::from_second(1_700_000_000).unwrap();
        assert_eq!(timestamp_utc_iso(fixed), "2023-11-14T22:13:20Z");
        let now = now_utc_iso();
        assert!(now.ends_with('Z'));
        assert!(now.parse::<jiff::Timestamp>().is_ok());
    }

    #[test]
    fn has_no_symlink_ancestors_accepts_plain_paths_and_rejects_missing_ancestors() {
        let temp = TempDirGuard::new("ancestors");
        let nested = temp.0.join("nested");
        fs::create_dir_all(&nested).unwrap();
        assert!(has_no_symlink_ancestors(&nested.join("target.txt")));
        assert!(has_no_symlink_ancestors(Path::new("relative_leaf.txt")));
        assert!(!has_no_symlink_ancestors(
            &temp.0.join("missing_parent").join("leaf.txt")
        ));

        #[cfg(unix)]
        {
            let link = temp.0.join("link_dir");
            std::os::unix::fs::symlink(&nested, &link).unwrap();
            assert!(!has_no_symlink_ancestors(&link.join("leaf.txt")));
        }
    }

    #[test]
    fn parse_environment_handles_quotes_comments_duplicates_and_errors() {
        let parsed = parse_environment(
            "  # comment\n\nPORTAL_RUST_RUNTIME=\"1\"\nSINGLE='abc'\nMISMATCH=\"abc'\nRAW=plain=with=equals\nOVERRIDE=1\nOVERRIDE=2\n",
            &["PORTAL_RUST_"],
        )
        .unwrap();
        assert_eq!(
            parsed.get("PORTAL_RUST_RUNTIME").map(String::as_str),
            Some("1")
        );
        assert_eq!(parsed.get("SINGLE").map(String::as_str), Some("abc"));
        assert_eq!(parsed.get("MISMATCH").map(String::as_str), Some("\"abc'"));
        assert_eq!(
            parsed.get("RAW").map(String::as_str),
            Some("plain=with=equals")
        );
        assert_eq!(parsed.get("OVERRIDE").map(String::as_str), Some("2"));

        for invalid in [
            "lower=1",
            "1BAD=1",
            "=1",
            "NO_EQUALS",
            "KEY=val\x07",
            "KEY=\"val\x1b\"",
        ] {
            assert_eq!(
                parse_environment(invalid, &[]),
                Err(EnvParseError::InvalidPrivateEnvironment),
                "input={invalid:?}"
            );
        }

        assert_eq!(
            parse_environment("PORTAL_RUST_A=1\nPORTAL_RUST_A=2\n", &["PORTAL_RUST_"],),
            Err(EnvParseError::DuplicateNativeSetting)
        );
    }

    #[test]
    fn read_environment_reads_file_and_maps_missing_file_error() {
        let temp = TempDirGuard::new("env");
        let missing = temp.0.join("missing.env");
        assert_eq!(
            read_environment(&missing, &[]),
            Err(EnvParseError::InvalidPrivateEnvironment)
        );

        let env_path = temp.0.join("selfhost.env");
        fs::write(&env_path, "# head\r\nPORTAL_MODE='live'\r\n").unwrap();
        let parsed = read_environment(&env_path, &["PORTAL_"]).unwrap();
        assert_eq!(parsed.get("PORTAL_MODE").map(String::as_str), Some("live"));
    }
}
