//! Core QA utilities: error types, migration archive loading, UTF-8 stream
//! decoding, PDF evidence fixtures, bounded concurrency, and URL/env helpers.

use flate2::read::GzDecoder;
use luminovia_backend::identifiers::random_uuid_v4;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use super::db::{TestDatabase, quote_sql};

const CHECKOUT_PAYLOAD_SHA256: &str =
    "d4d4ad2f3864f30503f37fcf3b2bb615d13424711d578f2344da18103c4fdea3";
const CHECKOUT_PREFIX_COUNT: usize = 784;
const CHECKOUT_PREFIX_LAST: &str = "20261213161000";
const CHECKOUT_MAX_GZIP: usize = 4 << 20;
const CHECKOUT_MAX_PAYLOAD: usize = 10 << 20;
const MAX_MIGRATION_FILES: usize = 4096;
const MAX_MIGRATION_SQL_BYTES: usize = 32 << 20;
const MIGRATION_HEADER: &str = "luminovia-migrations-v1\nversion\tfilename\tsize\tsha256\n";

/// Uniform error type returned by QA harness operations, carrying optional
/// SQLSTATE, HTTP status, and structured API error codes for assertions.
#[derive(Debug, Clone)]
pub struct QaError {
    pub message: String,
    pub sqlstate: Option<String>,
    pub status: Option<u16>,
    pub error_code: Option<String>,
}

impl QaError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            sqlstate: None,
            status: None,
            error_code: None,
        }
    }

    pub fn sql(sqlstate: Option<String>, message: impl Into<String>) -> Self {
        let code = sqlstate.clone();
        Self {
            message: message.into(),
            sqlstate,
            status: None,
            error_code: code,
        }
    }

    pub fn http(status: u16, error_code: Option<String>, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            sqlstate: None,
            status: Some(status),
            error_code,
        }
    }

    /// Returns the SQLSTATE or structured API error code if available.
    pub fn code(&self) -> Option<&str> {
        self.sqlstate.as_deref().or(self.error_code.as_deref())
    }

    /// Checks whether the error message or code matches `pattern`.
    pub fn matches(&self, pattern: &str) -> bool {
        self.message.contains(pattern)
            || self.sqlstate.as_deref() == Some(pattern)
            || self.error_code.as_deref() == Some(pattern)
    }
}

impl fmt::Display for QaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for QaError {}

impl From<std::io::Error> for QaError {
    fn from(err: std::io::Error) -> Self {
        Self::new(err.to_string())
    }
}

impl From<serde_json::Error> for QaError {
    fn from(err: serde_json::Error) -> Self {
        Self::new(err.to_string())
    }
}

impl From<reqwest::Error> for QaError {
    fn from(err: reqwest::Error) -> Self {
        Self::new(err.to_string())
    }
}

impl From<sqlx::Error> for QaError {
    fn from(err: sqlx::Error) -> Self {
        if let Some(db_err) = err.as_database_error() {
            let code = db_err.code().map(|c| c.into_owned());
            let mut msg = match code.as_deref() {
                Some(c) => format!("ERROR:  {c}: {}", db_err.message()),
                None => format!("ERROR:  {}", db_err.message()),
            };
            if let Some(pg_err) = db_err.try_downcast_ref::<sqlx::postgres::PgDatabaseError>() {
                if let Some(detail) = pg_err.detail() {
                    msg.push_str(&format!("\nDETAIL:  {detail}"));
                }
                if let Some(hint) = pg_err.hint() {
                    msg.push_str(&format!("\nHINT:  {hint}"));
                }
            }
            return Self::sql(code, msg);
        }
        Self::new(err.to_string())
    }
}

impl From<String> for QaError {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for QaError {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

/// Generates a random lowercase RFC 4122 v4 UUID string.
pub fn random_uuid() -> String {
    random_uuid_v4().expect("OS CSPRNG available for UUID generation")
}

/// Computes lowercase hexadecimal SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    luminovia_backend::hex::encode_lower(&Sha256::digest(bytes))
}

/// Resolves the repository root directory from `CARGO_MANIFEST_DIR` or cwd.
pub fn repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(parent) = manifest_dir.parent()
        && (parent.join("supabase/config.toml").exists()
            || parent.join("supabase/migration-history.gz").exists())
    {
        return parent.to_path_buf();
    }
    let cwd = std::env::current_dir().unwrap_or(manifest_dir);
    if cwd.join("supabase/config.toml").exists() {
        return cwd;
    }
    if let Some(parent) = cwd.parent()
        && parent.join("supabase/config.toml").exists()
    {
        return parent.to_path_buf();
    }
    cwd
}

/// Resolves the active isolated test workspace root (`PORTAL_TEST_ROOT` when
/// explicitly set, otherwise [`repo_root`]).
pub fn test_workspace_root() -> PathBuf {
    if let Some(configured) = std::env::var_os("PORTAL_TEST_ROOT").filter(|v| !v.is_empty()) {
        return PathBuf::from(configured);
    }
    repo_root()
}

/// Incremental UTF-8 stream decoder mirroring `scripts/testing/utf8-stream.mjs`,
/// buffering incomplete multi-byte sequences split across read chunks.
#[derive(Default)]
pub struct Utf8StreamCollector {
    pending: Vec<u8>,
    output: String,
}

impl Utf8StreamCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        self.pending.extend_from_slice(chunk);
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(valid) => {
                    self.output.push_str(valid);
                    self.pending.clear();
                    break;
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    if valid_up_to > 0 {
                        // Safe because `valid_up_to` is guaranteed valid UTF-8.
                        let prefix = String::from_utf8_lossy(&self.pending[..valid_up_to]);
                        self.output.push_str(&prefix);
                        self.pending.drain(..valid_up_to);
                    }
                    match err.error_len() {
                        Some(invalid_len) => {
                            self.output.push('\u{FFFD}');
                            self.pending.drain(..invalid_len);
                        }
                        None => {
                            // Incomplete UTF-8 sequence at the end of the chunk.
                            break;
                        }
                    }
                }
            }
        }
    }

    pub fn finish(mut self) -> String {
        if !self.pending.is_empty() {
            self.output
                .push_str(&String::from_utf8_lossy(&self.pending));
            self.pending.clear();
        }
        self.output
    }
}

/// Collects UTF-8 text from an async reader without corrupting multi-byte
/// characters split across chunks.
pub async fn collect_utf8<R: AsyncRead + Unpin>(mut reader: R) -> Result<String, QaError> {
    let mut collector = Utf8StreamCollector::new();
    let mut buf = [0_u8; 8192];
    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        collector.push(&buf[..n]);
    }
    Ok(collector.finish())
}

fn valid_migration_version(version: &str) -> bool {
    if version.len() != 14 || !version.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        version[..4].parse::<u16>(),
        version[4..6].parse::<u8>(),
        version[6..8].parse::<u8>(),
    ) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year != 0 && (1..=days).contains(&day)
}

fn parse_migration_filename(name: &str) -> Result<&str, QaError> {
    let stem = name
        .strip_suffix(".sql")
        .ok_or_else(|| QaError::new(format!("Invalid migration filename: {name}")))?;
    let (version, label) = stem
        .split_once('_')
        .ok_or_else(|| QaError::new(format!("Invalid migration filename: {name}")))?;
    if !valid_migration_version(version)
        || label.is_empty()
        || name.len() > 255
        || !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(QaError::new(format!("Invalid migration filename: {name}")));
    }
    Ok(version)
}

fn load_checkout_migrations() -> Result<BTreeMap<String, String>, QaError> {
    let root = repo_root();
    let archive_path = root.join("supabase/migration-history.gz");
    let loose_dir = root.join("supabase/migrations");
    let mut entries: BTreeMap<String, String> = BTreeMap::new();
    let mut total_bytes: usize = 0;

    if archive_path.is_file() {
        let compressed = fs::read(&archive_path)?;
        if compressed.len() > CHECKOUT_MAX_GZIP {
            return Err(QaError::new("Migration archive exceeds size bound"));
        }
        let mut decoder = GzDecoder::new(compressed.as_slice());
        let mut raw = Vec::new();
        decoder
            .by_ref()
            .take(CHECKOUT_MAX_PAYLOAD as u64 + 1)
            .read_to_end(&mut raw)?;
        if raw.len() > CHECKOUT_MAX_PAYLOAD || !decoder.into_inner().is_empty() {
            return Err(QaError::new("Invalid compressed migration archive"));
        }
        if sha256_hex(&raw) != CHECKOUT_PAYLOAD_SHA256 {
            return Err(QaError::new("Migration history payload digest mismatch"));
        }
        let end = raw
            .windows(2)
            .position(|w| w == b"\n\n")
            .ok_or_else(|| QaError::new("Missing migration manifest separator"))?;
        let manifest = std::str::from_utf8(&raw[..=end])
            .map_err(|_| QaError::new("Non-UTF-8 migration manifest"))?
            .strip_prefix(MIGRATION_HEADER)
            .ok_or_else(|| QaError::new("Unexpected migration manifest header"))?;
        let mut payload = &raw[end + 2..];
        let mut last_version = String::new();
        for row in manifest.split_terminator('\n') {
            let parts: Vec<&str> = row.split('\t').collect();
            if parts.len() != 4 {
                return Err(QaError::new("Malformed migration manifest row"));
            }
            let (version, name, len_str, expected_hash) = (parts[0], parts[1], parts[2], parts[3]);
            let size: usize = len_str
                .parse()
                .map_err(|_| QaError::new("Invalid migration size in manifest"))?;
            if size > payload.len() {
                return Err(QaError::new("Truncated migration payload"));
            }
            let (sql_bytes, rest) = payload.split_at(size);
            payload = rest;
            let parsed_ver = parse_migration_filename(name)?;
            if parsed_ver != version || sha256_hex(sql_bytes) != expected_hash {
                return Err(QaError::new(format!(
                    "Migration payload verification failed for {name}"
                )));
            }
            if !last_version.is_empty() && version <= last_version.as_str() {
                return Err(QaError::new(format!(
                    "Non-monotonic migration version {name}"
                )));
            }
            last_version = version.to_owned();
            let text = String::from_utf8(sql_bytes.to_vec())
                .map_err(|_| QaError::new(format!("Non-UTF-8 migration {name}")))?;
            total_bytes += text.len();
            entries.insert(name.to_owned(), text);
        }
        if !payload.is_empty()
            || entries.len() != CHECKOUT_PREFIX_COUNT
            || last_version != CHECKOUT_PREFIX_LAST
        {
            return Err(QaError::new("Incomplete migration archive prefix"));
        }
    }

    if loose_dir.is_dir() {
        let mut names = Vec::new();
        for dir_entry in fs::read_dir(&loose_dir)? {
            let dir_entry = dir_entry?;
            let file_name = dir_entry
                .file_name()
                .into_string()
                .map_err(|_| QaError::new("Non-UTF-8 migration filename"))?;
            names.push((file_name, dir_entry.path()));
        }
        names.sort_by(|a, b| a.0.cmp(&b.0));
        let mut prev_ver = entries
            .keys()
            .next_back()
            .map(|n| n[..14].to_owned())
            .unwrap_or_default();
        for (name, path) in names {
            if entries.len() >= MAX_MIGRATION_FILES {
                return Err(QaError::new("Too many migration files"));
            }
            let version = parse_migration_filename(&name)?.to_owned();
            if !prev_ver.is_empty() && version <= prev_ver {
                return Err(QaError::new(format!(
                    "Migration {name} overlaps or predates earlier history"
                )));
            }
            let text = fs::read_to_string(&path)?;
            if text.trim().is_empty() || text.contains('\0') {
                return Err(QaError::new(format!("Invalid migration contents: {name}")));
            }
            total_bytes += text.len();
            if total_bytes > MAX_MIGRATION_SQL_BYTES {
                return Err(QaError::new("Total migration SQL exceeds size bound"));
            }
            prev_ver = version;
            entries.insert(name, text);
        }
    }

    if entries.is_empty() {
        return Err(QaError::new(
            "No migrations found in supabase/migration-history.gz or supabase/migrations",
        ));
    }
    Ok(entries)
}

static MIGRATIONS_CACHE: OnceLock<BTreeMap<String, String>> = OnceLock::new();

/// Returns the cached chronological migration map (`filename -> SQL text`),
/// matching `scripts/testing/migration-files.mjs`.
pub fn migration_map() -> Result<&'static BTreeMap<String, String>, QaError> {
    if let Some(cached) = MIGRATIONS_CACHE.get() {
        return Ok(cached);
    }
    let loaded = load_checkout_migrations()?;
    let _ = MIGRATIONS_CACHE.set(loaded);
    Ok(MIGRATIONS_CACHE
        .get()
        .expect("migrations cache initialized immediately before get"))
}

/// Returns sorted migration filenames (`YYYYMMDDHHMMSS_name.sql`).
pub fn migration_names() -> Result<Vec<&'static str>, QaError> {
    Ok(migration_map()?.keys().map(String::as_str).collect())
}

/// Reads the SQL source text of a named migration.
pub fn read_migration_text(name: &str) -> Result<&'static str, QaError> {
    migration_map()?
        .get(name)
        .map(String::as_str)
        .ok_or_else(|| QaError::new(format!("Unknown migration: {name}")))
}

/// Builds a structurally valid PDF 1.4 containing fictional test data only,
/// matching `scripts/testing/accounting-pdf.mjs`.
pub fn accounting_test_pdf(label: Option<&str>) -> Vec<u8> {
    let raw = label.unwrap_or("Fictional accounting evidence - no real invoice.");
    let mut escaped = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '(' | ')' | '\\') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    let stream = format!("BT /F1 10 Tf 20 60 Td ({escaped}) Tj ET");
    let obj4 = format!(
        "<< /Length {} >>\nstream\n{stream}\nendstream",
        stream.len()
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 120] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
        obj4.as_str(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len() + 1);
    offsets.push(0_usize);
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let start = pdf.len();
    pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in &offsets[1..] {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    ));
    pdf.into_bytes()
}

/// Seeded document metadata returned by [`seed_accounting_evidence_document`].
#[derive(Debug, Clone)]
pub struct AccountingEvidenceSeed {
    pub document: String,
    pub version: String,
    pub sha: String,
}

/// Registers fictional PDF metadata without touching Storage, matching
/// `seedAccountingEvidenceDocument` in `scripts/testing/accounting-pdf.mjs`.
pub async fn seed_accounting_evidence_document(
    db: &TestDatabase,
    owner: &str,
    status: &str,
    same_hash: Option<&str>,
) -> Result<AccountingEvidenceSeed, QaError> {
    let document = random_uuid();
    let version = random_uuid();
    let key = random_uuid();
    let sha = match same_hash {
        Some(h) => h.to_owned(),
        None => sha256_hex(document.as_bytes()),
    };
    let obj_path = format!("{owner}/{version}");
    let stmt = format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\
           values({doc},{own},{own},'personal','material','Fictional evidence.pdf','application/pdf',100,{st},{k});\
         insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)\
           values({ver},{doc},{own},{k},1,{obj},'Fictional evidence.pdf','application/pdf',100,{sha_q},{st});\
         update public.documents set current_version_id={ver} where id={doc};",
        doc = quote_sql(&document),
        own = quote_sql(owner),
        st = quote_sql(status),
        k = quote_sql(&key),
        ver = quote_sql(&version),
        obj = quote_sql(&obj_path),
        sha_q = quote_sql(&sha),
    );
    db.sql(&stmt).await?;
    Ok(AccountingEvidenceSeed {
        document,
        version,
        sha,
    })
}

/// Runs independent async tasks with bounded concurrency (`limit`), failing fast
/// on the first error, matching `scripts/testing/run-bounded.mjs`.
pub async fn run_bounded<T, F, Fut>(items: Vec<T>, limit: usize, f: F) -> Result<(), QaError>
where
    T: Send + 'static,
    F: Fn(T, usize) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<(), QaError>> + Send + 'static,
{
    if limit == 0 {
        return Err(QaError::new(
            "A positive integer concurrency limit is required.",
        ));
    }
    let sem = Arc::new(Semaphore::new(limit));
    let func = Arc::new(f);
    let mut set = JoinSet::new();
    for (index, item) in items.into_iter().enumerate() {
        let permit = sem
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| QaError::new(e.to_string()))?;
        let func = Arc::clone(&func);
        set.spawn(async move {
            let _permit = permit;
            func(item, index).await
        });
    }
    while let Some(res) = set.join_next().await {
        match res {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                set.abort_all();
                return Err(err);
            }
            Err(join_err) => {
                set.abort_all();
                return Err(QaError::new(format!("Bounded task panicked: {join_err}")));
            }
        }
    }
    Ok(())
}

/// Reads simple `KEY=VALUE` lines from `.env*` files without shell evaluation.
pub fn load_env_file(path: &Path) -> Result<BTreeMap<String, String>, QaError> {
    let content = fs::read_to_string(path)?;
    let mut out = BTreeMap::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let mut val = val.trim().to_owned();
        if ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
            && val.len() >= 2
        {
            val = val[1..val.len() - 1].to_owned();
        }
        out.insert(key.to_owned(), val);
    }
    Ok(out)
}

/// Parsed components of a validated credential-free loopback HTTP URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackHttpUrl {
    pub origin: String,
    pub host: String,
    pub port: u16,
    pub base_path: String,
}

/// Validates that `raw` is a credential-free `http://` (or `https://` when
/// `allow_https` is true) URL targeting `127.0.0.1`, `localhost`, or `[::1]`.
pub fn parse_loopback_url(
    raw: &str,
    label: &str,
    allow_https: bool,
) -> Result<LoopbackHttpUrl, QaError> {
    let (scheme, rest) = if let Some(rest) = raw.strip_prefix("http://") {
        ("http", rest)
    } else if allow_https && let Some(rest) = raw.strip_prefix("https://") {
        ("https", rest)
    } else {
        let kind = if allow_https { "HTTP/HTTPS" } else { "HTTP" };
        return Err(QaError::new(format!(
            "{label} must be a credential-free loopback {kind} URL."
        )));
    };
    let (authority, path_part) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(QaError::new(format!(
            "{label} must be a credential-free loopback HTTP URL."
        )));
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let close = after_bracket.find(']').ok_or_else(|| {
            QaError::new(format!(
                "{label} must be a credential-free loopback HTTP URL."
            ))
        })?;
        let host = format!("[{}]", &after_bracket[..close]);
        let tail = &after_bracket[close + 1..];
        let port = if tail.is_empty() {
            default_port
        } else if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| QaError::new(format!("{label} has invalid port")))?
        } else {
            return Err(QaError::new(format!("{label} has invalid authority")));
        };
        (host, port)
    } else if let Some((h, p)) = authority.split_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| QaError::new(format!("{label} has invalid port")))?;
        (h.to_owned(), port)
    } else {
        (authority.to_owned(), default_port)
    };
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]") {
        return Err(QaError::new(format!("{label} must target loopback")));
    }
    let origin = format!("{scheme}://{authority}");
    let base_path = path_part.split(['?', '#']).next().unwrap_or("").to_owned();
    Ok(LoopbackHttpUrl {
        origin,
        host,
        port,
        base_path,
    })
}

/// Polls an `Unpin` future while catching synchronous panics so async fixtures
/// can execute cleanup before resuming unwinding. Zero `unsafe`.
pub struct CatchUnwindFuture<F>(pub F);

impl<F: std::future::Future + Unpin> std::future::Future for CatchUnwindFuture<F> {
    type Output = std::thread::Result<F::Output>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            std::pin::Pin::new(&mut self.0).poll(cx)
        }));
        match res {
            Ok(std::task::Poll::Pending) => std::task::Poll::Pending,
            Ok(std::task::Poll::Ready(val)) => std::task::Poll::Ready(Ok(val)),
            Err(payload) => std::task::Poll::Ready(Err(payload)),
        }
    }
}

/// Asserts that a JSON value represents a number equal to `expected`, tolerating
/// PostgreSQL `numeric` values serialized as JSON floats (e.g. `200.0` vs `200`).
pub fn assert_json_num_eq(actual: &serde_json::Value, expected: f64, context: &str) {
    let got = actual.as_f64();
    assert!(
        got.is_some_and(|v| (v - expected).abs() < 1e-9),
        "{context}: expected numeric {expected}, got {actual}"
    );
}

/// Validates that `raw` is a credential-free `http://` URL targeting
/// `127.0.0.1`, `localhost`, or `[::1]`, returning normalized origin and port.
pub fn parse_loopback_http_url(raw: &str, label: &str) -> Result<LoopbackHttpUrl, QaError> {
    parse_loopback_url(raw, label, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_loopback_url_supports_http_and_candidate_https() {
        let http = parse_loopback_http_url("http://127.0.0.1:55321", "SUPABASE_URL").unwrap();
        assert_eq!(http.origin, "http://127.0.0.1:55321");
        assert_eq!(http.port, 55321);

        assert!(parse_loopback_http_url("https://127.0.0.1:44001", "SUPABASE_URL").is_err());

        let https = parse_loopback_url("https://127.0.0.1:44001", "SUPABASE_URL", true).unwrap();
        assert_eq!(https.origin, "https://127.0.0.1:44001");
        assert_eq!(https.port, 44001);
        assert_eq!(https.host, "127.0.0.1");

        assert!(parse_loopback_url("https://example.invalid:44001", "SUPABASE_URL", true).is_err());
    }
}
