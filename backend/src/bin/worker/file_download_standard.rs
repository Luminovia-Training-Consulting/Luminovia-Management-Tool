//! Standard caller-authorized clean-file download, with audit and a final
//! version/access check before the bytes leave the service.
use super::document_store::digest_matches;
use super::{document_session::uuid, file_download_http::Service};
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

const MAX_FILE_SIZE: usize = 100 * 1024 * 1024;

pub(super) async fn handle(
    service: &Service,
    token: &str,
    actor: &str,
    input: &Value,
) -> Result<(Vec<u8>, String, String), (u16, &'static str)> {
    if token.is_empty() || !uuid(actor) {
        return Err((401, "authentication_required"));
    }
    let Some(action) = input.get("action").and_then(Value::as_str) else {
        return Err((400, "invalid_request"));
    };
    let Some(id) = input
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| uuid(id))
    else {
        return Err((400, "invalid_request"));
    };
    let requested_version = match input.get("version_id") {
        None => None,
        Some(value) => match value.as_str().filter(|id| uuid(id)) {
            Some(id) => Some(id),
            None => return Err((400, "invalid_request")),
        },
    };
    if action != "download" || input.get("version_id").is_some() && requested_version.is_none() {
        return Err((400, "invalid_request"));
    }

    let document = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":id}),
        )
        .await
        .map_err(|_| (403, "access_denied"))?;
    if !document.is_object() {
        return Err((403, "access_denied"));
    }
    let document_id = document["id"]
        .as_str()
        .filter(|value| uuid(value))
        .ok_or((403, "access_denied"))?;
    let version_id = requested_version
        .or_else(|| document["current_version_id"].as_str())
        .filter(|value| uuid(value))
        .ok_or((409, "file_not_clean"))?;

    let version = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":document_id,"p_version_id":version_id}),
        )
        .await
        .map_err(|_| (503, "download_unavailable"))?;
    if !version.is_object()
        || version["status"] != "clean"
        || !version["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case(version_id))
    {
        return Err((409, "file_not_clean"));
    }
    let object_path = version["object_path"]
        .as_str()
        .filter(|path| !path.is_empty())
        .ok_or((409, "file_not_clean"))?;
    let size = version["size_bytes"]
        .as_u64()
        .and_then(|size| usize::try_from(size).ok())
        .filter(|size| (1..=MAX_FILE_SIZE).contains(size))
        .ok_or((409, "file_not_clean"))?;
    let sha256 = match &version["sha256"] {
        Value::Null => None,
        Value::String(value) if valid_digest(value) => Some(value.as_str()),
        _ => return Err((409, "file_not_clean")),
    };
    let original_name = version["original_name"]
        .as_str()
        .ok_or((503, "download_unavailable"))?;
    let mime = version["mime_type"]
        .as_str()
        .filter(|mime| !mime.is_empty())
        .ok_or((503, "download_unavailable"))?;

    let bytes = service.clean(object_path, size).await.map_err(|status| {
        if status == 409 {
            (409, "file_not_clean")
        } else if status == 404 {
            (404, "file_not_found")
        } else {
            (503, "download_unavailable")
        }
    })?;
    if bytes.len() != size || sha256.is_some_and(|expected| !digest_matches(&bytes, expected)) {
        return Err((409, "file_not_clean"));
    }

    // The visibility query is repeated after the Storage read because the
    // caller may have lost resource access while the download was in flight.
    let current = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":document_id}),
        )
        .await
        .map_err(|_| (403, "access_denied"))?;
    if !current.is_object()
        || !current["id"]
            .as_str()
            .is_some_and(|id| id.eq_ignore_ascii_case(document_id))
    {
        return Err((403, "access_denied"));
    }

    let admin_download = matches!(
        current["scope"].as_str(),
        Some("personal" | "job_before" | "job_after")
    ) && matches!(
        current["kind"].as_str(),
        Some("material" | "invoice" | "participant_submission")
    );
    if admin_download {
        service
            .evidence(
                token,
                "record_admin_file_download",
                &json!({"p_actor_id":actor,"p_resource_id":document_id}),
            )
            .await
            .map_err(|_| (503, "download_unavailable"))?;
    } else {
        let receipt = service
            .evidence(
                token,
                "record_document_download",
                &json!({
                    "p_actor_id":actor,
                    "p_document_id":document_id,
                    "p_version_id":version_id,
                    "p_sha256":version["sha256"],
                }),
            )
            .await
            .map_err(|_| (503, "download_unavailable"))?;
        if receipt != Value::Bool(true) {
            return Err((503, "download_unavailable"));
        }
    }

    let latest = service
        .rpc(
            token,
            "file_delivery_metadata",
            &json!({"p_document_id":document_id,"p_version_id":version_id}),
        )
        .await
        .map_err(|_| (503, "download_unavailable"))?;
    if !same_version(&version, &latest) {
        return Err((403, "access_denied"));
    }

    Ok((bytes, mime.to_owned(), download_disposition(original_name)))
}

fn same_version(before: &Value, after: &Value) -> bool {
    after.is_object()
        && after["status"] == "clean"
        && [
            "id",
            "object_path",
            "size_bytes",
            "sha256",
            "original_name",
            "mime_type",
        ]
        .iter()
        .all(|key| before.get(*key) == after.get(*key))
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(super) fn download_disposition(input: &str) -> String {
    let normalized: String = input.nfc().collect();
    let base = normalized
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|character| !character.is_control())
        .collect::<String>();
    let mut name = base.trim().to_owned();
    if name.encode_utf16().count() > 200 {
        let suffix = name
            .rsplit_once('.')
            .filter(|(_, extension)| {
                (1..=8).contains(&extension.len())
                    && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
            })
            .map(|(_, extension)| format!(".{extension}"))
            .unwrap_or_default();
        let limit = 200usize.saturating_sub(suffix.encode_utf16().count());
        let mut truncated = String::new();
        let mut units = 0;
        for character in name.chars() {
            let width = character.len_utf16();
            if units + width > limit {
                break;
            }
            units += width;
            truncated.push(character);
        }
        truncated.push_str(&suffix);
        name = truncated;
    }
    let mut encoded = String::new();
    for byte in name.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'!' | b'~') {
            encoded.push(*byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    format!("attachment; filename*=UTF-8''{encoded}")
}
