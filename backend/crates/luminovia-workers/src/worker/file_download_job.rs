//! Caller scoped job source downloads. The metadata RPC establishes the
//! authorized source and is rechecked around storage reads and the audit.
use super::file_download_flow::{Download, DownloadBody, DownloadReply};
use super::file_download_standard::download_disposition;
use super::uuid;
use serde_json::{Value, json};

const MAX_SOURCE_BYTES: usize = 10 * 1024 * 1024;

#[derive(Clone)]
struct Source {
    sha256: String,
    file_name: String,
    /// Keep the raw JSON form so null, absent, and a number retain the same
    /// equality behavior as the legacy object's optional property.
    max_bytes: Option<Value>,
    limit: usize,
}

pub(super) async fn handle(
    service: &super::file_download_http::Service,
    token: &str,
    actor: &str,
    input: &Value,
) -> Download {
    let action = input.get("action").and_then(Value::as_str);
    let Some(job_id) = input
        .get("job_id")
        .and_then(Value::as_str)
        .filter(|s| uuid(s))
    else {
        return Err((400, "invalid_request"));
    };
    let Some(source_id) = input
        .get("source_id")
        .and_then(Value::as_str)
        .filter(|s| uuid(s))
    else {
        return Err((400, "invalid_request"));
    };
    if !matches!(action, Some("job_source_available" | "job_source_download")) {
        return Err((400, "invalid_request"));
    }
    let available_only = action == Some("job_source_available");

    let Some(source) = select(service, token, job_id, source_id).await else {
        return Err((403, "access_denied"));
    };
    let path = format!("course-sources/{}.pdf", source.sha256);

    if available_only {
        let available = service.exists(&path).await.unwrap_or(false);
        if !matches_source(
            select(service, token, job_id, source_id).await.as_ref(),
            &source,
        ) {
            return Err((403, "access_denied"));
        }
        if !available {
            return Err((404, "file_not_found"));
        }
        return Ok(DownloadReply {
            body: DownloadBody::Empty,
            mime: String::new(),
            meta: String::new(),
            content_length: None,
            etag: None,
        });
    }

    let stream = match service
        .open_clean_stream(&path, source.limit, false, true, Some(&source.sha256))
        .await
        .map_err(super::document_store::CleanError::status)
    {
        Ok(stream) => stream,
        Err(404) => return Err((404, "file_not_found")),
        Err(409) => return Err((409, "file_not_clean")),
        Err(_) => return Err((503, "download_unavailable")),
    };
    if !matches_source(
        select(service, token, job_id, source_id).await.as_ref(),
        &source,
    ) {
        return Err((403, "access_denied"));
    }

    let recorded = service
        .evidence(
            token,
            "record_job_source_download",
            &json!({
                "p_actor_id": actor,
                "p_job_id": job_id,
                "p_source_id": source_id,
            }),
        )
        .await
        .is_ok_and(|value| value == Value::Bool(true));
    if !recorded {
        return Err((503, "download_unavailable"));
    }
    if !matches_source(
        select(service, token, job_id, source_id).await.as_ref(),
        &source,
    ) {
        return Err((403, "access_denied"));
    }

    let content_length = stream.content_length();
    let etag = stream.etag();
    Ok(DownloadReply {
        body: DownloadBody::Stream(Box::new(stream)),
        mime: "application/pdf".to_owned(),
        meta: download_disposition(&source.file_name),
        content_length,
        etag,
    })
}

async fn select(
    service: &super::file_download_http::Service,
    token: &str,
    job_id: &str,
    source_id: &str,
) -> Option<Source> {
    let value = service
        .rpc(
            token,
            "job_source_metadata",
            &json!({"p_job_id": job_id, "p_source_id": source_id}),
        )
        .await
        .ok()?;
    parse_source(&value)
}

fn parse_source(value: &Value) -> Option<Source> {
    let object = value.as_object()?;
    let sha256 = object.get("sha256")?.as_str()?;
    let file_name = object.get("file_name")?.as_str()?;
    if !luminovia_domain::upload_policy::canonical_sha256(sha256)
        || super::upload_form::safe_name(file_name).is_empty()
    {
        return None;
    }
    let max_bytes = object.get("max_bytes").cloned();
    let limit = match max_bytes.as_ref() {
        None | Some(Value::Null) => MAX_SOURCE_BYTES,
        Some(Value::Number(number)) => {
            let value = usize::try_from(number.as_u64()?).ok()?;
            if value == 0 || value > MAX_SOURCE_BYTES {
                return None;
            }
            value
        }
        _ => return None,
    };
    Some(Source {
        sha256: sha256.to_owned(),
        file_name: file_name.to_owned(),
        max_bytes,
        limit,
    })
}

fn matches_source(current: Option<&Source>, original: &Source) -> bool {
    current.is_some_and(|current| {
        current.sha256 == original.sha256
            && current.file_name == original.file_name
            && current.max_bytes == original.max_bytes
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_stable_authorized_source_can_be_delivered() {
        let data = json!({"sha256":"a".repeat(64),"file_name":"source.pdf","max_bytes":512});
        let original = parse_source(&data).unwrap();
        assert_eq!(original.limit, 512);
        assert!(matches_source(parse_source(&data).as_ref(), &original));
        assert!(!matches_source(None, &original));
        for (key, value) in [
            ("file_name", json!("different.pdf")),
            ("sha256", json!("b".repeat(64))),
            ("max_bytes", json!(1024)),
        ] {
            let mut changed = data.clone();
            changed[key] = value;
            assert!(!matches_source(parse_source(&changed).as_ref(), &original));
        }
        for (key, value) in [
            ("sha256", json!("A".repeat(64))),
            ("file_name", json!("../")),
            ("max_bytes", json!(0)),
            ("max_bytes", json!(MAX_SOURCE_BYTES + 1)),
            ("max_bytes", json!("512")),
        ] {
            let mut invalid = data.clone();
            invalid[key] = value;
            assert!(parse_source(&invalid).is_none());
        }
    }
}
