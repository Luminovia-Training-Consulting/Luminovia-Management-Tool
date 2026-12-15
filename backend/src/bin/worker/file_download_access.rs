//! Caller-scoped authorization and integrity checks for legacy file downloads.
use super::file_download_http::Service;
use super::file_download_standard::download_disposition as disposition;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MAX_BYTES: usize = 10 * 1024 * 1024;
type Failure = (u16, &'static str);

pub(super) async fn handle(
    service: &Service,
    token: &str,
    actor: &str,
    input: &Value,
) -> Result<(Vec<u8>, String, String), Failure> {
    let object = input.as_object().ok_or((400, "invalid_request"))?;
    let action = input["action"].as_str().ok_or((400, "invalid_request"))?;
    match action {
        "course_peer_feedback_download" => {
            if object.len() != 4
                || !uuid(input["run_id"].as_str())
                || !uuid(input["version_id"].as_str())
                || !integer(&input["round"], 1, 999_999_999)
            {
                return Err((400, "invalid_request"));
            }
            let run = lower(input["run_id"].as_str().unwrap());
            let version = lower(input["version_id"].as_str().unwrap());
            let round = input["round"].as_u64().unwrap();
            let grant = service
                .rpc(
                    token,
                    "course_peer_feedback_attachment",
                    &json!({
                        "p_run_id":run,"p_round_number":round,"p_version_id":version
                    }),
                )
                .await
                .map_err(|_| (403, "access_denied"))?;
            let (sha, mime, size) =
                check_grant(&grant, &version, &["application/pdf", "text/plain"], 1)?;
            let path = storage_path(
                service,
                token,
                "peer_feedback",
                &version,
                &sha,
                &run,
                Some(round),
            )
            .await?;
            let bytes = verified(service, &path, size, &sha).await?;
            let after = service
                .rpc(
                    token,
                    "course_peer_feedback_attachment",
                    &json!({
                        "p_run_id":run,"p_round_number":round,"p_version_id":version
                    }),
                )
                .await
                .map_err(|_| (403, "access_denied"))?;
            if after["version_id"] != version || after["sha256"] != sha {
                return Err((403, "access_denied"));
            }
            let (name, mime) = if mime == "application/pdf" {
                ("peer-attachment.pdf", mime)
            } else {
                ("peer-attachment.txt", mime)
            };
            Ok((bytes, mime.to_owned(), disposition(name)))
        }
        "expense_receipt_download" => {
            if object.len() != 3
                || !uuid(input["expense_id"].as_str())
                || !uuid(input["version_id"].as_str())
            {
                return Err((400, "invalid_request"));
            }
            let expense = lower(input["expense_id"].as_str().unwrap());
            let version = lower(input["version_id"].as_str().unwrap());
            let args = json!({"p_expense_id":expense,"p_version_id":version});
            let grant = service
                .rpc(token, "expense_receipt_download", &args)
                .await
                .map_err(|_| (403, "access_denied"))?;
            let (sha, mime, size) = check_grant(
                &grant,
                &version,
                &["application/pdf", "image/jpeg", "image/png", "image/webp"],
                1,
            )?;
            let evidence_args = json!({"p_kind":"expense","p_target_id":expense,
                "p_version_id":version,"p_sha256":sha});
            let evidence = service
                .evidence(token, "file_evidence_metadata", &evidence_args)
                .await
                .map_err(|_| (403, "access_denied"))?;
            let path = evidence["object_path"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or((403, "access_denied"))?;
            let bytes = verified(service, path, size, &sha).await?;
            let current = service
                .rpc(token, "expense_receipt_download", &args)
                .await
                .map_err(|_| (403, "access_denied"))?;
            if current["version_id"] != version
                || current["sha256"] != sha
                || current["name"] != grant["name"]
                || current["mime_type"] != grant["mime_type"]
                || current["size_bytes"] != grant["size_bytes"]
            {
                return Err((403, "access_denied"));
            }
            let receipt = service
                .evidence(
                    token,
                    "record_evidence_download",
                    &json!({
                        "p_kind":"expense","p_target_id":expense,"p_version_id":version,
                        "p_sha256":sha,"p_actor_id":actor
                    }),
                )
                .await
                .map_err(|_| (503, "download_unavailable"))?;
            if receipt != Value::Bool(true) {
                return Err((503, "download_unavailable"));
            }
            let final_grant = service
                .rpc(token, "expense_receipt_download", &args)
                .await
                .map_err(|_| (403, "access_denied"))?;
            if final_grant["version_id"] != version
                || final_grant["sha256"] != sha
                || final_grant["name"] != grant["name"]
                || final_grant["mime_type"] != grant["mime_type"]
                || final_grant["size_bytes"] != grant["size_bytes"]
            {
                return Err((403, "access_denied"));
            }
            let name = grant["name"].as_str().ok_or((403, "access_denied"))?;
            Ok((bytes, mime.to_owned(), disposition(name)))
        }
        "course_scorm_download" | "course_h5p_download" => {
            if object.len() != 3
                || !uuid(input["run_id"].as_str())
                || !uuid(input["version_id"].as_str())
            {
                return Err((400, "invalid_request"));
            }
            let run = lower(input["run_id"].as_str().unwrap());
            let version = lower(input["version_id"].as_str().unwrap());
            let kind = if action == "course_h5p_download" {
                "h5p_package"
            } else {
                "scorm_package"
            };
            let rpc = if action == "course_h5p_download" {
                "course_h5p_download"
            } else {
                "course_scorm_download"
            };
            let args = json!({"p_run_id":run,"p_version_id":version});
            let grant = service
                .rpc(token, rpc, &args)
                .await
                .map_err(|_| (403, "access_denied"))?;
            let (sha, _mime, size) = check_grant(&grant, &version, &[], 4)?;
            let path = storage_path(service, token, kind, &version, &sha, &run, None).await?;
            let bytes = verified(service, &path, size, &sha).await?;
            let after = service
                .rpc(token, rpc, &args)
                .await
                .map_err(|_| (403, "access_denied"))?;
            if after["version_id"] != version || after["sha256"] != sha {
                return Err((403, "access_denied"));
            }
            let name = grant["name"].as_str().ok_or((403, "access_denied"))?;
            Ok((bytes, "application/zip".into(), disposition(name)))
        }
        _ => Err((400, "invalid_request")),
    }
}

fn check_grant<'a>(
    grant: &'a Value,
    version: &str,
    mimes: &[&str],
    minimum: usize,
) -> Result<(String, &'a str, usize), Failure> {
    let sha = grant["sha256"]
        .as_str()
        .filter(|s| digest(s))
        .ok_or((403, "access_denied"))?;
    let mime = if mimes.is_empty() {
        // SCORM and H5P grants contain package metadata without a MIME field.
        "application/zip"
    } else {
        grant["mime_type"].as_str().ok_or((403, "access_denied"))?
    };
    let size = grant["size_bytes"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or((403, "access_denied"))?;
    if grant["version_id"] != version
        || (!mimes.is_empty() && !mimes.contains(&mime))
        || size < minimum
        || size > MAX_BYTES
    {
        return Err((403, "access_denied"));
    }
    Ok((sha.to_owned(), mime, size))
}

async fn storage_path(
    service: &Service,
    token: &str,
    kind: &str,
    version: &str,
    sha: &str,
    run: &str,
    round: Option<u64>,
) -> Result<String, Failure> {
    let value = service
        .evidence(
            token,
            "learning_file_storage_path",
            &json!({
                "p_kind":kind,"p_version_id":version,"p_sha256":sha,
                "p_run_id":run,"p_round_number":round
            }),
        )
        .await
        .map_err(|_| (403, "access_denied"))?;
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or((403, "access_denied"))
}

async fn verified(
    service: &Service,
    path: &str,
    size: usize,
    sha: &str,
) -> Result<Vec<u8>, Failure> {
    let bytes = service
        .clean(path, size)
        .await
        .map_err(|_| (503, "download_unavailable"))?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    if bytes.len() != size || digest != sha {
        return Err((503, "download_integrity_failed"));
    }
    Ok(bytes)
}

fn uuid(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        v.len() == 36
            && v.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
    })
}
fn lower(value: &str) -> String {
    value.to_ascii_lowercase()
}
fn integer(value: &Value, min: u64, max: u64) -> bool {
    value.as_u64().is_some_and(|n| n >= min && n <= max)
}
fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
