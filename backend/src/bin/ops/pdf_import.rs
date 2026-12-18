//! Import exact catalogue PDFs into private Storage on the Luminovia KVM.
//!
//! Ported from `scripts/import-job-source-pdfs.py`.

use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

pub const NETWORK: &str = "luminovia-portal-backend";
pub const BUCKET: &str = "portal-clean";
pub const PREFIX: &str = "course-sources/";
pub const MAX_BYTES: usize = 10 * 1024 * 1024;
const DB_CONTAINER: &str = "luminovia-supabase-db-1";
const GATEWAY_CONTAINER: &str = "luminovia-supabase-api-gw-1";
const FUNCTIONS_CONTAINER: &str = "luminovia-supabase-functions-1";

#[derive(Debug)]
pub enum ImportError {
    Coded(&'static str),
    Http(u16),
    Other(String),
}

impl ImportError {
    pub fn format_exit_message(&self) -> String {
        match self {
            Self::Coded(code) => format!("Catalogue import failed: {code}"),
            Self::Http(status) => format!("Private Storage request failed with HTTP {status}"),
            Self::Other(kind) => format!("Catalogue import failed: {kind}"),
        }
    }
}

/// Validates `<64 lowercase hex>.pdf` and returns the 64-character digest stem.
pub fn validate_pdf_filename(name: &str) -> Option<&str> {
    let stem = name.strip_suffix(".pdf")?;
    is_lower_hex(stem, 64).then_some(stem)
}

fn docker_output(args: &[&str]) -> Result<Vec<u8>, ImportError> {
    let output = Command::new("docker")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|err| ImportError::Other(err.kind().to_string()))?;
    if !output.status.success() {
        return Err(ImportError::Other("CalledProcessError".to_owned()));
    }
    Ok(output.stdout)
}

fn inspect_container(container: &str) -> Result<Value, ImportError> {
    let raw = docker_output(&["inspect", container])?;
    let items: Vec<Value> =
        serde_json::from_slice(&raw).map_err(|_| ImportError::Other("ValueError".to_owned()))?;
    let item = items
        .into_iter()
        .next()
        .ok_or_else(|| ImportError::Other("ValueError".to_owned()))?;
    if item
        .get("State")
        .and_then(|s| s.get("Running"))
        .and_then(Value::as_bool)
        != Some(true)
    {
        return Err(ImportError::Coded("required_container_stopped"));
    }
    Ok(item)
}

/// Extracts the container IPv4/IPv6 address on `NETWORK`.
pub fn extract_network_ip(item: &Value) -> Result<String, ImportError> {
    item.get("NetworkSettings")
        .and_then(|ns| ns.get("Networks"))
        .and_then(|nets| nets.get(NETWORK))
        .and_then(|net| net.get("IPAddress"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| ImportError::Other("KeyError".to_owned()))
}

/// Extracts an environment variable from `Config.Env` of an inspected container.
pub fn extract_container_env(item: &Value, key: &str) -> Result<String, ImportError> {
    let env_entries = item
        .get("Config")
        .and_then(|c| c.get("Env"))
        .and_then(Value::as_array)
        .ok_or_else(|| ImportError::Other("KeyError".to_owned()))?;
    for entry in env_entries {
        if let Some(line) = entry.as_str()
            && let Some((k, v)) = line.split_once('=')
            && k == key
        {
            return Ok(v.to_owned());
        }
    }
    Err(ImportError::Other("KeyError".to_owned()))
}

fn db_query(sql: &str) -> Result<Vec<String>, ImportError> {
    let raw = docker_output(&[
        "exec",
        DB_CONTAINER,
        "psql",
        "-XAt",
        "-v",
        "ON_ERROR_STOP=1",
        "-U",
        "supabase_admin",
        "-d",
        "postgres",
        "-c",
        sql,
    ])?;
    let text = String::from_utf8(raw).map_err(|_| ImportError::Other("ValueError".to_owned()))?;
    Ok(text.lines().map(str::to_owned).collect())
}

/// Collects and validates staged `<sha256>.pdf` files against `expected` catalogue digests.
pub fn collect_validated_sources(
    directory: &Path,
    expected: &HashSet<String>,
) -> Result<BTreeMap<String, Vec<u8>>, ImportError> {
    let mut entries: Vec<PathBuf> = fs::read_dir(directory)
        .map_err(|_| ImportError::Other("OSError".to_owned()))?
        .map(|res| res.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| ImportError::Other("OSError".to_owned()))?;
    entries.sort();

    let mut sources = BTreeMap::new();
    for path in entries {
        let meta =
            fs::symlink_metadata(&path).map_err(|_| ImportError::Other("OSError".to_owned()))?;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(ImportError::Coded("unexpected_source_input"))?;
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(ImportError::Coded("unexpected_source_input"));
        }
        let Some(digest) = validate_pdf_filename(file_name) else {
            return Err(ImportError::Coded("unexpected_source_input"));
        };
        let len = meta.len();
        if !expected.contains(digest) || len == 0 || len > MAX_BYTES as u64 {
            return Err(ImportError::Coded("source_does_not_match_catalogue"));
        }
        let data = fs::read(&path).map_err(|_| ImportError::Other("OSError".to_owned()))?;
        if data.len() > MAX_BYTES || !data.starts_with(b"%PDF-") || sha256_hex(&data) != digest {
            return Err(ImportError::Coded("source_bytes_do_not_match_catalogue"));
        }
        sources.insert(digest.to_owned(), data);
    }

    if sources.is_empty() {
        return Err(ImportError::Coded("no_sources_found"));
    }
    Ok(sources)
}

fn bucket_privacy_query() -> String {
    Query::select()
        .column("public")
        .from(("storage", "buckets"))
        .and_where(Expr::col("id").eq(BUCKET))
        .to_string(PostgresQueryBuilder)
}

fn expected_sources_query() -> String {
    Query::select()
        .column("sha256")
        .from(("public", "building_block_sources"))
        .to_string(PostgresQueryBuilder)
}

fn existing_objects_query() -> String {
    Query::select()
        .column("name")
        .from(("storage", "objects"))
        .and_where(Expr::col("bucket_id").eq(BUCKET))
        .and_where(Expr::col("name").like(format!("{PREFIX}%")))
        .to_string(PostgresQueryBuilder)
}

/// Imports missing verified PDFs into private Storage and verifies every stored object's digest.
pub async fn import_sources(directory: &Path) -> Result<Value, ImportError> {
    if db_query(&bucket_privacy_query())? != ["f"] {
        return Err(ImportError::Coded("source_bucket_must_be_private"));
    }
    let expected: HashSet<String> = db_query(&expected_sources_query())?
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let existing: HashSet<String> = db_query(&existing_objects_query())?
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();

    let gateway = inspect_container(GATEWAY_CONTAINER)?;
    let functions = inspect_container(FUNCTIONS_CONTAINER)?;
    let ip = extract_network_ip(&gateway)?;
    let key = extract_container_env(&functions, "SUPABASE_SERVICE_ROLE_KEY")?;

    let sources = collect_validated_sources(directory, &expected)?;

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| ImportError::Other("ClientError".to_owned()))?;

    let base = format!("http://{ip}:8000/storage/v1/object/{BUCKET}/");
    let mut created: usize = 0;

    for (digest, data) in &sources {
        let object_path = format!("{PREFIX}{digest}.pdf");
        let object_url = format!("{base}{object_path}");
        if !existing.contains(&object_path) {
            let response = client
                .post(&object_url)
                .header("apikey", &key)
                .header("Authorization", format!("Bearer {key}"))
                .header("Content-Type", "application/pdf")
                .header("Cache-Control", "no-store")
                .header("x-upsert", "false")
                .body(data.clone())
                .send()
                .await
                .map_err(|_| ImportError::Other("RequestError".to_owned()))?;
            if !response.status().is_success() {
                return Err(ImportError::Http(response.status().as_u16()));
            }
            created += 1;
        }

        let response = client
            .get(&object_url)
            .header("apikey", &key)
            .header("Authorization", format!("Bearer {key}"))
            .send()
            .await
            .map_err(|_| ImportError::Other("RequestError".to_owned()))?;
        if !response.status().is_success() {
            return Err(ImportError::Http(response.status().as_u16()));
        }
        let stored = response
            .bytes()
            .await
            .map_err(|_| ImportError::Other("RequestError".to_owned()))?;
        if stored.len() > MAX_BYTES || sha256_hex(&stored) != *digest {
            return Err(ImportError::Coded("stored_source_digest_mismatch"));
        }
    }

    Ok(serde_json::json!({
        "verified": sources.len(),
        "created": created,
        "catalogue_total": expected.len(),
    }))
}

/// CLI entrypoint for `--import-job-pdfs`.
pub async fn run_import_job_pdfs(args: &[String]) -> ExitCode {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        eprintln!(
            "Usage: luminovia-ops --import-job-pdfs <directory>\nPrivate staging directory containing only SHA256.pdf files."
        );
        return ExitCode::SUCCESS;
    }

    let [dir] = args else {
        eprintln!("Usage: luminovia-ops --import-job-pdfs <directory>");
        return ExitCode::FAILURE;
    };

    match import_sources(Path::new(dir)).await {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{}", err.format_exit_message());
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_pdf_filenames_and_rejects_bad_inputs() {
        let valid_bytes = b"%PDF-1.7\nhello";
        let digest = sha256_hex(valid_bytes);
        assert_eq!(
            validate_pdf_filename(&format!("{digest}.pdf")),
            Some(digest.as_str())
        );
        assert_eq!(validate_pdf_filename("not-a-hash.pdf"), None);
        assert_eq!(validate_pdf_filename(&format!("{}.txt", digest)), None);
        assert_eq!(
            validate_pdf_filename(&format!("{}.pdf", digest.to_uppercase())),
            None
        );
    }

    #[test]
    fn collect_validated_sources_enforces_catalogue_and_pdf_header() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pdf_bytes = b"%PDF-1.4\n%test\n";
        let digest = sha256_hex(pdf_bytes);
        let mut expected = HashSet::new();
        expected.insert(digest.clone());

        let file_path = dir.path().join(format!("{digest}.pdf"));
        fs::write(&file_path, pdf_bytes).unwrap();
        let collected = collect_validated_sources(dir.path(), &expected).unwrap();
        assert_eq!(
            collected.get(&digest).map(Vec::as_slice),
            Some(&pdf_bytes[..])
        );

        // Corrupt bytes -> digest mismatch
        fs::write(&file_path, b"%PDF-1.4\ntampered").unwrap();
        assert!(matches!(
            collect_validated_sources(dir.path(), &expected),
            Err(ImportError::Coded("source_bytes_do_not_match_catalogue"))
        ));

        // Non-PDF header with matching digest -> rejected
        let non_pdf = b"NOT-A-PDF";
        let bad_digest = sha256_hex(non_pdf);
        expected.insert(bad_digest.clone());
        fs::remove_file(&file_path).unwrap();
        fs::write(dir.path().join(format!("{bad_digest}.pdf")), non_pdf).unwrap();
        assert!(matches!(
            collect_validated_sources(dir.path(), &expected),
            Err(ImportError::Coded("source_bytes_do_not_match_catalogue"))
        ));
    }

    #[test]
    fn inspects_container_json_extractors() {
        let gw = serde_json::json!({
            "NetworkSettings": {
                "Networks": {
                    "luminovia-portal-backend": {
                        "IPAddress": "172.22.0.5"
                    }
                }
            }
        });
        assert_eq!(extract_network_ip(&gw).unwrap(), "172.22.0.5");

        let fn_container = serde_json::json!({
            "Config": {
                "Env": [
                    "OTHER=1",
                    "SUPABASE_SERVICE_ROLE_KEY=secret-role-key"
                ]
            }
        });
        assert_eq!(
            extract_container_env(&fn_container, "SUPABASE_SERVICE_ROLE_KEY").unwrap(),
            "secret-role-key"
        );
    }

    #[test]
    fn renders_catalogue_and_storage_queries_via_sea_query() {
        assert_eq!(
            bucket_privacy_query(),
            r#"SELECT "public" FROM "storage"."buckets" WHERE "id" = 'portal-clean'"#
        );
        assert_eq!(
            expected_sources_query(),
            r#"SELECT "sha256" FROM "public"."building_block_sources""#
        );
        assert_eq!(
            existing_objects_query(),
            r#"SELECT "name" FROM "storage"."objects" WHERE "bucket_id" = 'portal-clean' AND "name" LIKE 'course-sources/%'"#
        );
    }
}
