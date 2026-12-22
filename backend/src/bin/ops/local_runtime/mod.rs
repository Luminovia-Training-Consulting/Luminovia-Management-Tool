//! Native Rust local runtime, supervisor, QA memory/snapshot, and CLI modules.
//!
//! Replaces:
//! - `scripts/runtime-cli.mjs`
//! - `scripts/runtime-supervisor.mjs`
//! - `scripts/runtime-lib.mjs`
//! - `scripts/runtime-network.mjs`
//! - `scripts/runtime-snapshot.mjs`
//! - `scripts/runtime-local-check.mjs`
//! - `scripts/runtime-persistence-check.mjs`
//! - `scripts/runtime-qa-memory.mjs`
//!
//! Reuses `local_ops.rs` for `local-bootstrap`, `local-credentials`,
//! `local-env`, `local-functions-ready`, `local-reset`, and `local-seed`.

pub mod check;
pub mod cli;
pub mod command;
pub mod helpers;
pub mod migration;
pub mod network;
pub mod persistence;
mod persistence_probe;
pub mod qa_memory {
    //! Disk-backed temporary root and available-memory preflight checks for local QA.
    //!
    //! Ported from `scripts/runtime-qa-memory.mjs` and `scripts/runtime-qa-memory.test.mjs`.

    use super::{RuntimeError, RuntimeErrorKind};
    use std::fs;
    use std::path::{Path, PathBuf};

    const GIB: u64 = 1024 * 1024 * 1024;
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    const TMPFS_MAGIC: u64 = 0x0102_1994;
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    const RAMFS_MAGIC: u64 = 0x8584_58f6;

    /// Selects a writable disk-backed temporary directory with injectable filesystem probes.
    pub fn local_qa_temp_root_with<FStat, FAccess>(
        preferred: &Path,
        is_linux: bool,
        mut statfs_type: FStat,
        mut access_wx: FAccess,
    ) -> Result<PathBuf, RuntimeError>
    where
        FStat: FnMut(&Path) -> Result<u64, ()>,
        FAccess: FnMut(&Path) -> Result<(), ()>,
    {
        if !is_linux {
            return Ok(preferred.to_path_buf());
        }
        let var_tmp = Path::new("/var/tmp");
        let candidates: [&Path; 2] = [preferred, var_tmp];
        for (idx, candidate) in candidates.iter().enumerate() {
            if idx == 1 && *candidate == preferred {
                continue;
            }
            let Ok(fs_type) = statfs_type(candidate) else {
                continue;
            };
            if fs_type == TMPFS_MAGIC || fs_type == RAMFS_MAGIC {
                continue;
            }
            if access_wx(candidate).is_ok() {
                return Ok(candidate.to_path_buf());
            }
        }
        Err(RuntimeError::new(
            RuntimeErrorKind::Io,
            "Portal QA needs a writable disk-backed temporary directory. Set TMPDIR to a directory on disk.",
        ))
    }

    /// Keep large QA copies, browser profiles and temporary caches on disk.
    pub fn local_qa_temp_root() -> Result<PathBuf, RuntimeError> {
        let preferred = std::env::temp_dir();
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{Access, access, statfs};
            local_qa_temp_root_with(
                &preferred,
                true,
                |p| statfs(p).map(|s| s.f_type as u64).map_err(|_| ()),
                |p| access(p, Access::WRITE_OK | Access::EXEC_OK).map_err(|_| ()),
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            local_qa_temp_root_with(&preferred, false, |_| Err(()), |_| Err(()))
        }
    }

    /// Parses `MemAvailable: <kb> kB` from `/proc/meminfo` text.
    pub fn parse_mem_available_bytes(meminfo: &str) -> Option<u64> {
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemAvailable:") {
                let trimmed = rest.trim_start();
                let digits_len = trimmed.bytes().take_while(u8::is_ascii_digit).count();
                if digits_len == 0 {
                    continue;
                }
                let after_digits = &trimmed[digits_len..];
                if after_digits.trim() == "kB"
                    && let Ok(kb) = trimmed[..digits_len].parse::<u64>()
                {
                    return kb.checked_mul(1024);
                }
            }
        }
        None
    }

    /// Evaluates effective cgroup v2 or v1 memory headroom in bytes when a finite limit is active.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn cgroup_available_bytes_in(cgroup_v2_dir: &Path, cgroup_v1_dir: &Path) -> Option<u64> {
        // Check cgroup v2 (`memory.max` + `memory.current`).
        if let Ok(max_raw) = fs::read_to_string(cgroup_v2_dir.join("memory.max")) {
            let trimmed = max_raw.trim();
            if trimmed != "max"
                && let Ok(limit) = trimmed.parse::<u64>()
                && let Ok(cur_raw) = fs::read_to_string(cgroup_v2_dir.join("memory.current"))
                && let Ok(current) = cur_raw.trim().parse::<u64>()
            {
                return Some(limit.saturating_sub(current));
            }
        }
        // Check cgroup v1 (`memory.limit_in_bytes` + `memory.usage_in_bytes`).
        if let Ok(limit_raw) = fs::read_to_string(cgroup_v1_dir.join("memory.limit_in_bytes"))
            && let Ok(limit) = limit_raw.trim().parse::<u64>()
            && limit < (1_u64 << 60)
            && let Ok(usage_raw) = fs::read_to_string(cgroup_v1_dir.join("memory.usage_in_bytes"))
            && let Ok(usage) = usage_raw.trim().parse::<u64>()
        {
            return Some(limit.saturating_sub(usage));
        }
        None
    }

    #[cfg(target_os = "linux")]
    fn linux_cgroup_available_bytes() -> Option<u64> {
        let mut candidates = vec![PathBuf::from("/sys/fs/cgroup")];
        if let Ok(proc_cg) = fs::read_to_string("/proc/self/cgroup") {
            for line in proc_cg.lines() {
                if let Some(rel) = line.strip_prefix("0::") {
                    let rel_trimmed = rel.trim().trim_start_matches('/');
                    if !rel_trimmed.is_empty() {
                        let mut p = PathBuf::from("/sys/fs/cgroup");
                        for seg in rel_trimmed.split('/') {
                            if !seg.is_empty() && seg != ".." && seg != "." {
                                p.push(seg);
                                candidates.push(p.clone());
                            }
                        }
                    }
                }
            }
        }
        let v1_dir = Path::new("/sys/fs/cgroup/memory");
        let mut min_avail: Option<u64> = None;
        for dir in candidates {
            if let Some(avail) = cgroup_available_bytes_in(&dir, v1_dir) {
                min_avail = Some(min_avail.map_or(avail, |m| m.min(avail)));
            }
        }
        if min_avail.is_some() {
            return min_avail;
        }
        cgroup_available_bytes_in(Path::new("/sys/fs/cgroup"), v1_dir)
    }

    /// Checks available host and container memory against `minimum_gib` using injectable probes.
    pub fn assert_local_qa_memory_with<FRead, FAvail>(
        minimum_gib: f64,
        is_linux: bool,
        ci: Option<&str>,
        mut read_meminfo: FRead,
        mut available_in_container: FAvail,
    ) -> Result<(), RuntimeError>
    where
        FRead: FnMut() -> Result<String, ()>,
        FAvail: FnMut() -> Option<u64>,
    {
        if !is_linux || ci == Some("true") {
            return Ok(());
        }
        let host_available = read_meminfo()
            .ok()
            .and_then(|info| parse_mem_available_bytes(&info));
        let container_available = available_in_container();
        let available = match (host_available, container_available) {
            (Some(h), Some(c)) => h.min(c),
            (Some(h), None) => h,
            (None, Some(c)) => c,
            (None, None) => return Ok(()),
        };
        if (available as f64) < minimum_gib * (GIB as f64) {
            let report = if container_available == Some(available) {
                "The container allows"
            } else {
                "Linux reports"
            };
            return Err(RuntimeError::new(
                RuntimeErrorKind::Verification,
                format!(
                    "Local QA needs {minimum_gib} GiB of available memory at this stage. {report} {:.1} GiB. Wait for other heavy tasks to finish before running this check.",
                    (available as f64) / (GIB as f64)
                ),
            ));
        }
        Ok(())
    }

    /// Stop local QA before starting additional workers or Docker services under pressure.
    pub fn assert_local_qa_memory(minimum_gib: f64) -> Result<(), RuntimeError> {
        let ci = std::env::var("CI").ok();
        #[cfg(target_os = "linux")]
        {
            assert_local_qa_memory_with(
                minimum_gib,
                true,
                ci.as_deref(),
                || fs::read_to_string("/proc/meminfo").map_err(|_| ()),
                linux_cgroup_available_bytes,
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert_local_qa_memory_with(minimum_gib, false, ci.as_deref(), || Err(()), || None)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn local_linux_qa_places_snapshots_and_browser_temporaries_on_disk() {
            let statfs = |candidate: &Path| {
                if candidate == Path::new("/ram") {
                    Ok(TMPFS_MAGIC)
                } else {
                    Ok(0xef53)
                }
            };
            assert_eq!(
                local_qa_temp_root_with(Path::new("/ram"), true, statfs, |_| Ok(())).unwrap(),
                PathBuf::from("/var/tmp")
            );
            assert_eq!(
                local_qa_temp_root_with(Path::new("/qa-disk"), true, statfs, |_| Ok(())).unwrap(),
                PathBuf::from("/qa-disk")
            );
            let err =
                local_qa_temp_root_with(Path::new("/ram"), true, statfs, |_| Err(())).unwrap_err();
            assert!(err.message.contains("disk-backed temporary directory"));
        }

        #[test]
        fn local_preflight_rejects_insufficient_host_memory_and_preserves_ci_or_unreported_hosts() {
            let low = || Ok("MemTotal: 32000000 kB\nMemAvailable: 2097152 kB\n".to_owned());
            let err = assert_local_qa_memory_with(3.0, true, Some(""), low, || None).unwrap_err();
            assert!(
                err.message.contains("Linux reports 2.0 GiB"),
                "{}",
                err.message
            );
            assert!(assert_local_qa_memory_with(1.5, true, Some(""), low, || None).is_ok());
            assert!(assert_local_qa_memory_with(3.0, true, Some("true"), low, || None).is_ok());
            assert!(assert_local_qa_memory_with(3.0, false, Some(""), low, || None).is_ok());
            assert!(
                assert_local_qa_memory_with(3.0, true, Some(""), || Ok(String::new()), || None)
                    .is_ok()
            );
        }

        #[test]
        fn local_preflight_respects_lower_cgroup_limit_and_permits_exact_boundary() {
            let ok_host = || Ok("MemAvailable: 6291456 kB\n".to_owned());
            let cgroup_2g = || Some(2 * GIB);
            let err =
                assert_local_qa_memory_with(3.0, true, Some(""), ok_host, cgroup_2g).unwrap_err();
            assert!(
                err.message.contains("The container allows 2.0 GiB"),
                "{}",
                err.message
            );
            assert!(assert_local_qa_memory_with(2.0, true, Some(""), ok_host, cgroup_2g).is_ok());
            let low_host_err = assert_local_qa_memory_with(
                2.0,
                true,
                Some(""),
                || Ok("MemAvailable: 1048576 kB\n".to_owned()),
                cgroup_2g,
            )
            .unwrap_err();
            assert!(low_host_err.message.contains("Linux reports 1.0 GiB"));
            assert!(
                assert_local_qa_memory_with(3.0, true, Some("true"), ok_host, || {
                    panic!("CI must not read the cgroup");
                })
                .is_ok()
            );
        }

        #[test]
        fn local_preflight_catches_exhausted_cgroup_memory_without_proc_view() {
            let err = assert_local_qa_memory_with(1.0, true, Some(""), || Err(()), || Some(0))
                .unwrap_err();
            assert!(err.message.contains("The container allows 0.0 GiB"));
        }

        #[test]
        fn cgroup_available_bytes_reads_v2_and_v1_hierarchies() {
            let dir = tempfile::tempdir().unwrap();
            let v2 = dir.path().join("v2");
            let v1 = dir.path().join("v1");
            fs::create_dir_all(&v2).unwrap();
            fs::create_dir_all(&v1).unwrap();
            fs::write(v2.join("memory.max"), "max\n").unwrap();
            assert_eq!(cgroup_available_bytes_in(&v2, &v1), None);

            fs::write(v2.join("memory.max"), "4096\n").unwrap();
            fs::write(v2.join("memory.current"), "1096\n").unwrap();
            assert_eq!(cgroup_available_bytes_in(&v2, &v1), Some(3000));
        }
    }
}
pub mod redact {
    //! Output and log redaction for local runtime credentials, JWTs, API keys, and DB URLs.
    //!
    //! Ported from `scripts/runtime-lib.mjs` (`redact`) and `scripts/runtime-safety.test.mjs`.

    use super::super::local_ops;
    use std::path::Path;

    fn is_upper_secret_ident(s: &str) -> bool {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            && (s.contains("KEY")
                || s.contains("SECRET")
                || s.contains("PASSWORD")
                || s.contains("TOKEN"))
    }

    fn redact_json_secrets(input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'"'
                && let Some(key_end_rel) = bytes[i + 1..].iter().position(|&b| b == b'"')
            {
                let key_start = i + 1;
                let key_end = key_start + key_end_rel;
                let key = &input[key_start..key_end];
                if is_upper_secret_ident(key) {
                    let mut pos = key_end + 1;
                    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                        pos += 1;
                    }
                    if pos < bytes.len() && bytes[pos] == b':' {
                        pos += 1;
                        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                            pos += 1;
                        }
                        if pos < bytes.len()
                            && bytes[pos] == b'"'
                            && let Some(val_end_rel) =
                                bytes[pos + 1..].iter().position(|&b| b == b'"')
                        {
                            let val_end = pos + 1 + val_end_rel;
                            out.push_str(&input[i..=pos]);
                            out.push_str("[redacted]\"");
                            i = val_end + 1;
                            continue;
                        }
                    }
                }
            }
            let ch = input[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn redact_env_lines(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        for chunk in input.split_inclusive('\n') {
            let (line, nl) = chunk.strip_suffix('\n').map_or((chunk, ""), |l| (l, "\n"));
            let (line, cr) = line.strip_suffix('\r').map_or((line, ""), |l| (l, "\r"));
            if let Some((key, _val)) = line.split_once('=')
                && is_upper_secret_ident(key)
            {
                out.push_str(key);
                out.push_str("=[redacted]");
                out.push_str(cr);
                out.push_str(nl);
                continue;
            }
            out.push_str(chunk);
        }
        out
    }

    fn is_word_char(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }

    fn is_token_char(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
    }

    fn redact_jwts(input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i..].starts_with(b"eyJ") && (i == 0 || !is_word_char(bytes[i - 1])) {
                let mut pos = i + 3;
                while pos < bytes.len() && is_token_char(bytes[pos]) {
                    pos += 1;
                }
                if pos < bytes.len() && bytes[pos] == b'.' {
                    pos += 1;
                    let s2 = pos;
                    while pos < bytes.len() && is_token_char(bytes[pos]) {
                        pos += 1;
                    }
                    if pos > s2 && pos < bytes.len() && bytes[pos] == b'.' {
                        pos += 1;
                        let s3 = pos;
                        while pos < bytes.len() && is_token_char(bytes[pos]) {
                            pos += 1;
                        }
                        if pos > s3 && (pos == bytes.len() || !is_word_char(bytes[pos])) {
                            out.push_str("[redacted JWT]");
                            i = pos;
                            continue;
                        }
                    }
                }
            }
            let ch = input[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn redact_supabase_keys(input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0usize;
        while i < bytes.len() {
            let mut matched = false;
            for prefix in [b"sb_secret_".as_slice(), b"sb_publishable_".as_slice()] {
                if bytes[i..].starts_with(prefix) && (i == 0 || !is_word_char(bytes[i - 1])) {
                    let mut pos = i + prefix.len();
                    let start = pos;
                    while pos < bytes.len() && is_token_char(bytes[pos]) {
                        pos += 1;
                    }
                    if pos > start && (pos == bytes.len() || !is_word_char(bytes[pos])) {
                        out.push_str("[redacted key]");
                        i = pos;
                        matched = true;
                        break;
                    }
                }
            }
            if matched {
                continue;
            }
            let ch = input[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn redact_postgres_urls(input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0usize;
        while i < bytes.len() {
            let matched = if bytes[i..].starts_with(b"postgresql://") {
                Some(13)
            } else if bytes[i..].starts_with(b"postgres://") {
                Some(11)
            } else {
                None
            };
            if let Some(plen) = matched {
                let mut pos = i + plen;
                while pos < bytes.len()
                    && !bytes[pos].is_ascii_whitespace()
                    && !matches!(bytes[pos], b'"' | b'\'')
                {
                    pos += 1;
                }
                if pos > i + plen {
                    out.push_str("postgresql://[redacted]");
                    i = pos;
                    continue;
                }
            }
            let ch = input[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    /// Redacts known key/JWT/database patterns and saved `.env.test.local` secrets.
    pub fn redact(checkout: &Path, value: &str) -> String {
        let mut text = redact_json_secrets(value);
        text = redact_env_lines(&text);
        for (key, secret) in local_ops::read_env_file(&checkout.join(".env.test.local")) {
            if (key.contains("KEY")
                || key.contains("SECRET")
                || key.contains("PASSWORD")
                || key.contains("TOKEN"))
                && secret.len() >= 8
            {
                text = text.replace(&secret, "[redacted local credential]");
            }
        }
        text = redact_jwts(&text);
        text = redact_supabase_keys(&text);
        redact_postgres_urls(&text)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn redacts_status_secrets_jwts_modern_keys_and_postgres_urls() {
            let dir = tempfile::tempdir().unwrap();
            let jwt = [
                "eyJhbGciOiJIUzI1NiJ9",
                "eyJyb2xlIjoiYW5vbiJ9",
                "SignatureSecret",
            ]
            .join(".");
            let sb_key = ["sb_secret_", "testing_key"].concat();
            let pg_url = [
                "postgresql://",
                "postgres:password@127.0.0.1:54322/postgres",
            ]
            .concat();
            let input = serde_json::json!({
                "JWT_SECRET": "plain-unprefixed-signing-secret",
                "S3_PROTOCOL_ACCESS_KEY_ID": "plain-access-id",
                "S3_PROTOCOL_ACCESS_KEY_SECRET": "plain-access-secret",
                "SERVICE_ROLE_KEY": jwt,
                "SECRET_KEY": sb_key,
                "DB_URL": pg_url,
            })
            .to_string();
            let safe = redact(dir.path(), &input);
            for token in [
                "plain-unprefixed-signing-secret",
                "plain-access-id",
                "plain-access-secret",
                jwt.as_str(),
                sb_key.as_str(),
                "postgres:password@",
            ] {
                assert!(!safe.contains(token), "leaked {token} in {safe}");
            }
            assert!(safe.contains("[redacted"));
        }
    }
}
#[cfg(test)]
pub mod snapshot {
    //! Filters and copies the sanitized source snapshot for isolated complete acceptance.
    //! Nested secrets, runtime remnants and symlink aliases are excluded.
    //!
    //! Ported from `scripts/runtime-snapshot.mjs` and `scripts/runtime-snapshot.test.mjs`.

    use super::{RuntimeError, RuntimeErrorKind};
    use std::fs;
    use std::path::{Component, Path, PathBuf};

    const GENERATED_DIRECTORIES: &[&str] = &[
        ".git",
        ".local",
        ".nuxt",
        ".output",
        ".theme",
        "node_modules",
        "dist",
        "coverage",
        "test-results",
        "playwright-report",
        "target",
        "__pycache__",
    ];

    fn normalize_components(path: &Path) -> Result<Vec<String>, ()> {
        let abs = std::path::absolute(path).map_err(|_| ())?;
        let mut parts = Vec::new();
        for comp in abs.components() {
            match comp {
                Component::Prefix(p) => parts.push(p.as_os_str().to_string_lossy().into_owned()),
                Component::RootDir => {}
                Component::CurDir => {}
                Component::ParentDir => {
                    parts.pop();
                }
                Component::Normal(seg) => {
                    let s = seg.to_str().ok_or(())?;
                    parts.push(s.to_owned());
                }
            }
        }
        Ok(parts)
    }

    fn relative_parts(source: &Path, source_root: &Path) -> Option<Vec<String>> {
        let root_parts = normalize_components(source_root).ok()?;
        let src_parts = normalize_components(source).ok()?;
        if src_parts.len() < root_parts.len() {
            return None;
        }
        let matches_prefix = root_parts.iter().zip(src_parts.iter()).all(|(a, b)| {
            #[cfg(windows)]
            {
                a.eq_ignore_ascii_case(b)
            }
            #[cfg(not(windows))]
            {
                a == b
            }
        });
        if !matches_prefix {
            return None;
        }
        Some(src_parts[root_parts.len()..].to_vec())
    }

    /// Returns `true` iff `source` is inside `source_root`, non-symlinked, and free of
    /// private, generated, or credential files.
    pub fn runtime_snapshot_source(source: &Path, source_root: &Path) -> bool {
        let Some(parts) = relative_parts(source, source_root) else {
            return false;
        };
        if parts.is_empty() {
            return true;
        }
        if parts.iter().any(|part| {
            GENERATED_DIRECTORIES.contains(&part.as_str())
                || (part.starts_with(".env") && part != ".env.example")
                || part.starts_with(".nuxt-")
                || part.ends_with(".tsbuildinfo")
                || part.ends_with(".pyc")
        }) {
            return false;
        }
        if parts.first().map(String::as_str) == Some("supabase")
            && parts
                .get(1)
                .is_some_and(|p| p == ".temp" || p == ".branches")
        {
            return false;
        }
        if parts.first().map(String::as_str) == Some("deploy")
            && parts.get(1).map(String::as_str) == Some("hostinger")
            && (parts[2..].iter().any(|p| p == "private" || p == "site")
                || parts.last().is_some_and(|p| p.ends_with(".env")))
        {
            return false;
        }
        fs::symlink_metadata(source).is_ok_and(|meta| !meta.file_type().is_symlink())
    }

    /// Recursively copies `source_root` to `dest_root`, keeping only entries admitted by
    /// [`runtime_snapshot_source`].
    pub fn copy_snapshot(source_root: &Path, dest_root: &Path) -> Result<(), RuntimeError> {
        if !runtime_snapshot_source(source_root, source_root) {
            return Err(RuntimeError::new(
                RuntimeErrorKind::Io,
                "Invalid snapshot source root.",
            ));
        }
        copy_dir_filtered(source_root, dest_root, source_root)
    }

    fn copy_dir_filtered(
        src_dir: &Path,
        dst_dir: &Path,
        source_root: &Path,
    ) -> Result<(), RuntimeError> {
        fs::create_dir_all(dst_dir).map_err(|e| {
            RuntimeError::new(
                RuntimeErrorKind::Io,
                format!(
                    "failed to create snapshot directory {}: {e}",
                    dst_dir.display()
                ),
            )
        })?;
        let mut entries: Vec<PathBuf> = fs::read_dir(src_dir)
            .map_err(|e| {
                RuntimeError::new(
                    RuntimeErrorKind::Io,
                    format!("failed to read directory {}: {e}", src_dir.display()),
                )
            })?
            .filter_map(|res| res.ok().map(|e| e.path()))
            .collect();
        entries.sort();

        for path in entries {
            if !runtime_snapshot_source(&path, source_root) {
                continue;
            }
            let Some(name) = path.file_name() else {
                continue;
            };
            let target = dst_dir.join(name);
            let meta = fs::symlink_metadata(&path).map_err(|e| {
                RuntimeError::new(
                    RuntimeErrorKind::Io,
                    format!("failed to stat {}: {e}", path.display()),
                )
            })?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                copy_dir_filtered(&path, &target, source_root)?;
            } else if meta.is_file() {
                fs::copy(&path, &target).map_err(|e| {
                    RuntimeError::new(
                        RuntimeErrorKind::Io,
                        format!(
                            "failed to copy {} to {}: {e}",
                            path.display(),
                            target.display()
                        ),
                    )
                })?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = meta.permissions().mode() & 0o777;
                    let _ = fs::set_permissions(&target, fs::Permissions::from_mode(mode));
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn put(root: &Path, rel: &str, value: &str) {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, value).unwrap();
        }

        fn collect_files(dir: &Path, base: &Path, out: &mut Vec<String>) {
            let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(|r| r.unwrap()).collect();
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let p = entry.path();
                if p.is_dir() {
                    collect_files(&p, base, out);
                } else {
                    let rel = p
                        .strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.push(rel);
                }
            }
        }

        #[test]
        fn qa_copy_omits_nested_private_env_generated_state_and_retains_examples() {
            let tmp = tempfile::tempdir().unwrap();
            let source = tmp.path().join("source");
            let output = tmp.path().join("snapshot");
            fs::create_dir_all(&source).unwrap();

            let private_value = "FICTIONAL_PRIVATE_VALUE_MUST_NOT_ENTER_QA";
            let mut retained = vec![
                "src/main.ts",
                "supabase/migrations/20261115120000_example.sql",
                ".env.example",
                "deploy/hostinger/.env.example",
                "deploy/hostinger/selfhost/.env.example",
                "deploy/hostinger/compose.yml",
            ];
            for name in &retained {
                put(
                    &source,
                    name,
                    &format!("Fictional public source/template {name}"),
                );
            }
            for excluded in [
                ".env.local",
                "src/nested/.env.production",
                "deploy/hostinger/.env",
                "deploy/hostinger/private/credentials.txt",
                "deploy/hostinger/selfhost/private/selfhost.env",
                "deploy/hostinger/site/index.html",
                "deploy/hostinger/selfhost/selfhost.env",
                "src/nested/.local/state.txt",
                "nested/node_modules/package/index.js",
                "nested/dist/bundle.js",
                "supabase/.temp/project-ref",
                "supabase/.branches/state",
                "nested/tsconfig.tsbuildinfo",
                "deploy/hostinger/updates/__pycache__/updater.pyc",
            ] {
                put(&source, excluded, private_value);
            }

            copy_snapshot(&source, &output).unwrap();
            let mut delivered = Vec::new();
            collect_files(&output, &output, &mut delivered);
            delivered.sort();
            retained.sort();
            assert_eq!(delivered, retained);
            for rel in delivered {
                let text = fs::read_to_string(output.join(rel)).unwrap();
                assert!(!text.contains(private_value));
            }
        }

        #[test]
        fn snapshot_rejects_paths_outside_source_root() {
            let tmp = tempfile::tempdir().unwrap();
            let source = tmp.path().join("source");
            let outside = tmp.path().join("outside-private.env");
            fs::create_dir_all(&source).unwrap();
            fs::write(&outside, "FICTIONAL_OUTSIDE_PRIVATE_VALUE").unwrap();
            assert!(!runtime_snapshot_source(&outside, &source));
            assert!(!runtime_snapshot_source(
                &source.join("../outside-private.env"),
                &source
            ));
        }

        #[cfg(unix)]
        #[test]
        fn snapshot_rejects_symlink_aliases() {
            use std::os::unix::fs::symlink;
            let tmp = tempfile::tempdir().unwrap();
            let source = tmp.path().join("source");
            let output = tmp.path().join("snapshot");
            let outside = tmp.path().join("outside-private.env");
            fs::create_dir_all(&source).unwrap();
            fs::write(&outside, "FICTIONAL_OUTSIDE_PRIVATE_VALUE").unwrap();
            put(&source, "src/main.ts", "Fictional legitimate source");
            symlink(&outside, source.join("src/looks-public.ts")).unwrap();
            assert!(!runtime_snapshot_source(&outside, &source));
            copy_snapshot(&source, &output).unwrap();
            let mut delivered = Vec::new();
            collect_files(&output, &output, &mut delivered);
            assert_eq!(delivered, vec!["src/main.ts"]);
            assert!(
                !fs::read_to_string(output.join("src/main.ts"))
                    .unwrap()
                    .contains("FICTIONAL_OUTSIDE_PRIVATE_VALUE")
            );
        }
    }
}
pub mod supervisor;
pub mod supervisor_dao;
mod supervisor_startup;

use std::fmt;

/// Protocol version stored in `.local/runtime.json` (`runtimeVersion`).
pub const RUNTIME_VERSION: u64 = 4;

/// Machine-distinguishable categories for local runtime and supervisor errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeErrorKind {
    PortalBindFailed,
    PortalProjectRunning,
    Config,
    Docker,
    Io,
    Network,
    Process,
    Timeout,
    Cancelled,
    Http,
    Verification,
    InvalidInput,
}

/// Typed operational error surfaced by local runtime management and supervision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeError {
    pub kind: RuntimeErrorKind,
    pub message: String,
}

impl RuntimeError {
    /// Creates a new `RuntimeError` with the specified category and message.
    pub fn new(kind: RuntimeErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// Creates a `PortalBindFailed` error (surfaced as actionable startup message).
    pub fn bind_failed(message: impl Into<String>) -> Self {
        Self::new(RuntimeErrorKind::PortalBindFailed, message)
    }

    /// Creates a `PortalProjectRunning` error (surfaced as actionable startup message).
    pub fn project_running(message: impl Into<String>) -> Self {
        Self::new(RuntimeErrorKind::PortalProjectRunning, message)
    }

    /// Creates a `Cancelled` error.
    pub fn cancelled(message: impl Into<String>) -> Self {
        Self::new(RuntimeErrorKind::Cancelled, message)
    }

    /// Returns `true` when this error message is safe and actionable for `.local/runtime.json`.
    pub const fn is_actionable_startup_error(&self) -> bool {
        matches!(
            self.kind,
            RuntimeErrorKind::PortalBindFailed | RuntimeErrorKind::PortalProjectRunning
        )
    }
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RuntimeError {}

impl From<String> for RuntimeError {
    fn from(message: String) -> Self {
        Self::new(RuntimeErrorKind::Process, message)
    }
}
