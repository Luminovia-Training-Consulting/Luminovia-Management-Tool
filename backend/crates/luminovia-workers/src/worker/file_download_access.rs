//! Caller-scoped authorization and integrity checks for legacy file downloads.
use super::document_store::{CleanError, CleanStream};
use super::file_download_flow::{Download, DownloadBody, DownloadReply};
use super::file_download_http::Service;
use super::file_download_standard::download_disposition as disposition;
use luminovia_domain::upload_policy::canonical_sha256 as digest;
use serde_json::{Value, json};

const MAX_BYTES: usize = 10 * 1024 * 1024;
type Failure = (u16, &'static str);

pub(super) async fn handle(service: &Service, token: &str, actor: &str, input: &Value) -> Download {
    let object = input.as_object().ok_or((400, "invalid_request"))?;
    let action = input["action"].as_str().ok_or((400, "invalid_request"))?;
    match action {
        "course_peer_feedback_download" => {
            if object.len() != 4 {
                return Err((400, "invalid_request"));
            }
            let run = uuid(&input["run_id"]).ok_or((400, "invalid_request"))?;
            let version = uuid(&input["version_id"]).ok_or((400, "invalid_request"))?;
            let round = integer(&input["round"], 1, 999_999_999).ok_or((400, "invalid_request"))?;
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
            let stream = verified(service, &path, size, &sha).await?;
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
            if !same_grant(&grant, &after) {
                return Err((403, "access_denied"));
            }
            let (name, mime) = if mime == "application/pdf" {
                ("peer-attachment.pdf", mime)
            } else {
                ("peer-attachment.txt", mime)
            };
            let content_length = stream.content_length();
            let etag = stream.etag();
            Ok(DownloadReply {
                body: DownloadBody::Stream(Box::new(stream)),
                mime: mime.to_owned(),
                meta: disposition(name),
                content_length,
                etag,
            })
        }
        "expense_receipt_download" => {
            if object.len() != 3 {
                return Err((400, "invalid_request"));
            }
            let expense = uuid(&input["expense_id"]).ok_or((400, "invalid_request"))?;
            let version = uuid(&input["version_id"]).ok_or((400, "invalid_request"))?;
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
            let stream = verified(service, path, size, &sha).await?;
            let current = service
                .rpc(token, "expense_receipt_download", &args)
                .await
                .map_err(|_| (403, "access_denied"))?;
            if !same_grant(&grant, &current) {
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
            if !same_grant(&grant, &final_grant) {
                return Err((403, "access_denied"));
            }
            let name = grant["name"].as_str().ok_or((403, "access_denied"))?;
            let content_length = stream.content_length();
            let etag = stream.etag();
            Ok(DownloadReply {
                body: DownloadBody::Stream(Box::new(stream)),
                mime: mime.to_owned(),
                meta: disposition(name),
                content_length,
                etag,
            })
        }
        "course_scorm_download" | "course_h5p_download" => {
            if object.len() != 3 {
                return Err((400, "invalid_request"));
            }
            let run = uuid(&input["run_id"]).ok_or((400, "invalid_request"))?;
            let version = uuid(&input["version_id"]).ok_or((400, "invalid_request"))?;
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
            let stream = verified(service, &path, size, &sha).await?;
            let after = service
                .rpc(token, rpc, &args)
                .await
                .map_err(|_| (403, "access_denied"))?;
            if !same_grant(&grant, &after) {
                return Err((403, "access_denied"));
            }
            let name = grant["name"].as_str().ok_or((403, "access_denied"))?;
            let content_length = stream.content_length();
            let etag = stream.etag();
            Ok(DownloadReply {
                body: DownloadBody::Stream(Box::new(stream)),
                mime: "application/zip".into(),
                meta: disposition(name),
                content_length,
                etag,
            })
        }
        _ => Err((400, "invalid_request")),
    }
}

/// Compare all delivery metadata after each remote read or receipt.
/// A refreshed grant can revoke access independently of a byte change.
fn same_grant(original: &Value, current: &Value) -> bool {
    current.is_object()
        && ["version_id", "sha256", "name", "mime_type", "size_bytes"]
            .into_iter()
            .all(|key| original.get(key) == current.get(key))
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
) -> Result<CleanStream, Failure> {
    service
        .open_clean_stream(path, size, true, false, Some(sha))
        .await
        .map_err(|error| match error {
            CleanError::Integrity => (503, "download_integrity_failed"),
            CleanError::Storage(_) => (503, "download_unavailable"),
        })
}

fn uuid(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|s| super::uuid(s))
        .map(str::to_ascii_lowercase)
}
fn integer(value: &Value, min: u64, max: u64) -> Option<u64> {
    value.as_u64().filter(|&n| n >= min && n <= max)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rechecks_all_delivery_fields_for_receipts_feedback_and_course_packages() {
        let mut grant =
            json!({"version_id":"v","sha256":"a".repeat(64),"size_bytes":4,"name":"content.zip"});
        assert_eq!(
            check_grant(&grant, "v", &[], 4).unwrap().1,
            "application/zip"
        );
        assert!(same_grant(&grant, &grant));
        assert!(check_grant(&grant, "v", &["application/pdf"], 1).is_err());
        grant["mime_type"] = json!("application/pdf");
        assert!(check_grant(&grant, "v", &["application/pdf"], 1).is_ok());
        assert!(!same_grant(&grant, &Value::Null));
        for key in grant.as_object().unwrap().keys() {
            let mut revoked = grant.clone();
            revoked.as_object_mut().unwrap().remove(key);
            assert!(!same_grant(&grant, &revoked), "{key}");
        }
        for size in [0, 3, MAX_BYTES + 1] {
            grant["size_bytes"] = json!(size);
            assert!(check_grant(&grant, "v", &[], 4).is_err());
        }
    }

    #[test]
    fn typed_validators_normalize_uuids_and_reject_out_of_range_inputs() {
        assert_eq!(
            uuid(&json!("ABCDEF12-3456-7890-ABCD-EF1234567890")).as_deref(),
            Some("abcdef12-3456-7890-abcd-ef1234567890")
        );
        assert_eq!(uuid(&json!("not-a-uuid")), None);
        assert_eq!(uuid(&Value::Null), None);
        assert_eq!(integer(&json!(1), 1, 999_999_999), Some(1));
        assert_eq!(integer(&json!(0), 1, 999_999_999), None);
        assert_eq!(integer(&json!(1_000_000_000), 1, 999_999_999), None);
        assert_eq!(integer(&json!("1"), 1, 999_999_999), None);
    }
}
