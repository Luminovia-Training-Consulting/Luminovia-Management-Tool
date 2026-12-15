//! Read only the caller's currently selected avatar version. The selected
//! version is checked on both sides of the object read so stale bytes never
//! escape after a profile change.
use super::{document_session::uuid, file_download_http::Service};
use serde_json::{Value, json};

const MAX_AVATAR: usize = 2 * 1024 * 1024;

pub(super) async fn handle(
    service: &Service,
    token: &str,
    actor: &str,
    input: &Value,
) -> Result<(Vec<u8>, String, String), (u16, &'static str)> {
    if token.is_empty() || !uuid(actor) {
        return Err((401, "authentication_required"));
    }
    let target = input
        .get("user_id")
        .and_then(Value::as_str)
        .filter(|value| uuid(value))
        .ok_or((400, "invalid_request"))?;
    let expected = input
        .get("version_id")
        .and_then(Value::as_str)
        .filter(|value| uuid(value));
    if input.get("version_id").is_some() && expected.is_none() {
        return Err((400, "invalid_request"));
    }

    let selection = || async {
        let value = service
            .rpc(token, "profile_avatar", &json!({"p_user_id": target}))
            .await?;
        Ok::<_, u16>(
            value
                .get("version_id")
                .and_then(Value::as_str)
                .filter(|version| uuid(version))
                .map(str::to_owned),
        )
    };

    let selected = selection()
        .await
        .map_err(|status| (status, "avatar_unavailable"))?
        .ok_or((404, "avatar_unavailable"))?;
    if expected.is_some_and(|version| version != selected) {
        return Err((409, "avatar_changed"));
    }

    let metadata = service
        .evidence(
            token,
            "file_evidence_metadata",
            &json!({
                "p_kind":"avatar",
                "p_target_id":target,
                "p_version_id":selected,
                "p_sha256":null,
                "p_grant":null
            }),
        )
        .await
        .map_err(|status| (status, "avatar_unavailable"))?;
    let document = metadata.get("document").unwrap_or(&Value::Null);
    let path = metadata
        .get("object_path")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or((404, "avatar_unavailable"))?;
    if metadata.get("id").and_then(Value::as_str) != Some(selected.as_str())
        || metadata.get("status").and_then(Value::as_str) != Some("clean")
        || metadata.get("mime_type").and_then(Value::as_str) != Some("image/png")
        || document.get("owner_id").and_then(Value::as_str) != Some(target)
        || document.get("scope").and_then(Value::as_str) != Some("personal")
        || document.get("kind").and_then(Value::as_str) != Some("avatar")
        || !document.get("deleted_at").is_some_and(Value::is_null)
    {
        return Err((403, "access_denied"));
    }
    let size = metadata
        .get("size_bytes")
        .and_then(Value::as_u64)
        .filter(|size| *size > 0 && *size <= MAX_AVATAR as u64)
        .ok_or((404, "avatar_unavailable"))? as usize;

    if selection()
        .await
        .map_err(|status| (status, "avatar_unavailable"))?
        .as_deref()
        != Some(selected.as_str())
    {
        return Err((409, "avatar_changed"));
    }
    let bytes = service
        .clean(path, MAX_AVATAR + 1)
        .await
        .map_err(|status| (status, "avatar_unavailable"))?;
    if bytes.len() != size {
        return Err((404, "avatar_unavailable"));
    }
    if luminovia_backend::invoice_repository::file_worker::validate_avatar_bytes(
        &bytes,
        MAX_AVATAR + 1,
    )
    .is_none()
    {
        return Err((422, "avatar_image_invalid"));
    }
    if selection()
        .await
        .map_err(|status| (status, "avatar_unavailable"))?
        .as_deref()
        != Some(selected.as_str())
    {
        return Err((403, "access_denied"));
    }

    Ok((bytes, "image/png".to_owned(), selected))
}
