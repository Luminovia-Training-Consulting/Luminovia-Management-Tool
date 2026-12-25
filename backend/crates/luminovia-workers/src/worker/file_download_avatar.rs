//! Read only the caller's currently selected avatar version. The selected
//! version is checked on both sides of the object read so stale bytes never
//! escape after a profile change.
use super::file_download_flow::{Download, DownloadBody, DownloadReply};
use super::{file_download_http::Service, uuid};
use serde_json::{Value, json};

const MAX_AVATAR: usize = 2 * 1024 * 1024;

pub(super) async fn handle(service: &Service, token: &str, actor: &str, input: &Value) -> Download {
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
    let (path, size) = parse_metadata(&metadata, &selected, target)?;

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
    if luminovia_db::invoice_repository::file_worker::validate_avatar_bytes(&bytes, MAX_AVATAR + 1)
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

    let content_length = Some(bytes.len() as u64);
    let etag = Some(format!("\"{selected}\""));
    Ok(DownloadReply {
        body: DownloadBody::Bytes(bytes),
        mime: "image/png".to_owned(),
        meta: selected,
        content_length,
        etag,
    })
}

fn parse_metadata<'a>(
    metadata: &'a Value,
    selected: &str,
    target: &str,
) -> Result<(&'a str, usize), (u16, &'static str)> {
    let document = metadata.get("document").unwrap_or(&Value::Null);
    let path = metadata
        .get("object_path")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or((404, "avatar_unavailable"))?;
    if metadata.get("id").and_then(Value::as_str) != Some(selected)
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
    Ok((path, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn metadata() -> Value {
        json!({"id":"version","status":"clean","mime_type":"image/png","object_path":"private/image/version","size_bytes":1024,"document":{"owner_id":"teacher","scope":"personal","kind":"avatar","deleted_at":null}})
    }
    #[test]
    fn avatar_metadata_requires_exact_clean_owned_personal_png_and_bounded_size() {
        let value = metadata();
        assert_eq!(
            parse_metadata(&value, "version", "teacher"),
            Ok(("private/image/version", 1024))
        );
        for (key, changed) in [
            ("id", json!("other")),
            ("status", json!("pending")),
            ("mime_type", json!("image/jpeg")),
        ] {
            let mut bad = value.clone();
            bad[key] = changed;
            assert_eq!(
                parse_metadata(&bad, "version", "teacher").unwrap_err().0,
                403
            );
        }
        for (key, changed) in [
            ("owner_id", json!("other")),
            ("scope", json!("shared")),
            ("kind", json!("document")),
            ("deleted_at", json!("deleted")),
        ] {
            let mut bad = value.clone();
            bad["document"][key] = changed;
            assert_eq!(
                parse_metadata(&bad, "version", "teacher").unwrap_err().0,
                403
            );
        }
        for size in [json!(0), json!(MAX_AVATAR + 1), json!("1024")] {
            let mut bad = value.clone();
            bad["size_bytes"] = size;
            assert_eq!(
                parse_metadata(&bad, "version", "teacher").unwrap_err().0,
                404
            );
        }
        for path in [json!(""), json!(null), json!(7)] {
            let mut bad = value.clone();
            bad["object_path"] = path;
            assert_eq!(
                parse_metadata(&bad, "version", "teacher").unwrap_err().0,
                404
            );
        }
    }
}
