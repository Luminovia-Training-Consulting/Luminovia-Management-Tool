//! Storage-only course document orchestration. Caller scoped RPCs authorize
//! both the initial grant and the final unchanged receipt after slow work.
use super::document_http::Service;
use super::{document_render::academy_pdf_brand, uuid};
use axum::{
    body::Body,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::Value;

use luminovia_domain::upload_policy::MAX_FILE_SIZE as MAX_STORED;
const MAX_PDF: usize = 5 * 1024 * 1024;

#[derive(Deserialize)]
struct Command {
    delivery: String,
    name: String,
    #[serde(rename = "renderLines")]
    render_lines: bool,
    journal: Option<String>,
    receipt: String,
    args: Value,
}

#[derive(Deserialize)]
struct DownloadPlan {
    path: String,
    sha256: String,
    #[serde(rename = "exactSize")]
    exact_size: Option<usize>,
    mime: String,
    filename: String,
}

#[derive(Debug)]
struct Failure(u16, &'static str);

pub(super) async fn handle(service: &Service, token: &str, body: Value) -> Response {
    match flow(service, token, body).await {
        Ok((bytes, mime, filename)) => file_response(bytes, &mime, &filename),
        Err(Failure(status, error)) => error_response(status, error),
    }
}

async fn flow(
    service: &Service,
    token: &str,
    body: Value,
) -> Result<(Vec<u8>, String, String), Failure> {
    let Some(kind) = body.get("kind").and_then(Value::as_str) else {
        return Err(Failure(400, "invalid_request"));
    };
    let initial_actor = match service.authenticate(token).await {
        Ok(Some(actor)) => actor,
        Ok(None) => return Err(Failure(401, "authentication_required")),
        Err(()) => return Err(Failure(503, "document_unavailable")),
    };
    let command = luminovia_db::invoice_repository::file_worker::document_input_value(&body)
        .ok_or(Failure(400, "invalid_request"))?;
    let command: Command =
        serde_json::from_value(command).map_err(|_| Failure(503, "document_unavailable"))?;
    if command.name.is_empty()
        || !command.args.is_object()
        || !matches!(command.delivery.as_str(), "storage" | "csv" | "pdf")
        || !matches!(command.receipt.as_str(), "none" | "submission" | "retained")
        || command.journal.as_deref().is_some_and(|id| !uuid(id))
        || command.render_lines != (command.args["p_render_lines"] == true)
    {
        return Err(Failure(503, "document_unavailable"));
    }
    let first = service
        .rpc(token, &command.name, &command.args)
        .await
        .map_err(|_| Failure(403, "document_unavailable"))?;
    if !first.is_object() {
        return Err(Failure(403, "document_unavailable"));
    }
    if kind == "attendance_session"
        && (first["report_scope"] != "session"
            || !first["sessions"].as_array().is_some_and(|rows| {
                rows.len() == 1
                    && rows[0]["id"].as_str().is_some_and(|id| {
                        body["id"]
                            .as_str()
                            .is_some_and(|requested| id == requested.to_ascii_lowercase())
                    })
            }))
    {
        return Err(Failure(403, "document_unavailable"));
    }
    if command.render_lines {
        if !first["render_lines"]
            .as_array()
            .is_some_and(|lines| !lines.is_empty() && lines.iter().all(Value::is_string))
        {
            return Err(Failure(403, "document_unavailable"));
        }
    } else if first.get("render_lines").is_some() {
        return Err(Failure(403, "document_unavailable"));
    }
    if kind == "qualification_passport"
        && (first["data"]["type"] != "qualification_passport"
            || first["data"]["locale"] != body["locale"]
            || !digest(first["hash"].as_str()))
    {
        return Err(Failure(403, "document_unavailable"));
    }
    let attendance = matches!(kind, "attendance" | "attendance_session");
    let render_kind = if attendance { "attendance" } else { kind };
    let brand =
        academy_pdf_brand(render_kind, &first).map_err(|_| Failure(503, "document_unavailable"))?;
    let brand_prefix = if brand.is_some() {
        "course"
    } else {
        "luminovia"
    };
    let (bytes, mime, filename) = match command.delivery.as_str() {
        "storage" => {
            let plan = service
                .document_download(&body, &first)
                .await
                .map_err(|_| Failure(503, "document_unavailable"))?
                .ok_or(Failure(403, "document_unavailable"))?;
            let plan: DownloadPlan =
                serde_json::from_value(plan).map_err(|_| Failure(403, "document_unavailable"))?;
            if plan.path.is_empty()
                || !digest(Some(&plan.sha256))
                || plan
                    .exact_size
                    .is_some_and(|size| size == 0 || size > MAX_STORED)
                || plan.mime.is_empty()
                || plan.filename.is_empty()
            {
                return Err(Failure(403, "document_unavailable"));
            }
            let bytes = service
                .download(&plan.path, plan.exact_size, &plan.sha256)
                .await
                .map_err(|_| Failure(503, "document_integrity_failed"))?;
            let filename = sanitize_filename(&plan.filename);
            (bytes, plan.mime, filename)
        }
        "csv" => {
            if first["report_scope"] != "session" {
                return Err(Failure(403, "document_unavailable"));
            }
            let Some(csv) = first["csv"].as_str() else {
                return Err(Failure(403, "document_unavailable"));
            };
            if !csv.starts_with('\u{feff}') || !digest(first["facts_sha256"].as_str()) {
                return Err(Failure(403, "document_unavailable"));
            }
            let id = body["id"]
                .as_str()
                .ok_or(Failure(403, "document_unavailable"))?;
            (
                csv.as_bytes().to_vec(),
                "text/csv; charset=utf-8".to_owned(),
                format!("{brand_prefix}-attendance-{id}.csv"),
            )
        }
        "pdf" => {
            let locale = if kind == "assignment_confirmation" {
                body["locale"].as_str()
            } else {
                None
            };
            let bytes = match service.render(render_kind, &first, brand, locale).await {
                Ok(bytes) => bytes,
                Err(422) => return Err(Failure(422, "unsupported_glyph")),
                Err(_) => return Err(Failure(503, "document_unavailable")),
            };
            if bytes.len() < 5 || bytes.len() > MAX_PDF || &bytes[..5] != b"%PDF-" {
                return Err(Failure(503, "document_unavailable"));
            }
            let filename = if kind == "assignment_confirmation" {
                match body["locale"].as_str() {
                    Some("de") => "luminovia-auftragsbestaetigung.pdf".to_owned(),
                    Some("en") => "luminovia-assignment-confirmation.pdf".to_owned(),
                    _ => format!("{brand_prefix}-{kind}.pdf"),
                }
            } else {
                format!("{brand_prefix}-{kind}.pdf")
            };
            (bytes, "application/pdf".to_owned(), filename)
        }
        _ => return Err(Failure(503, "document_unavailable")),
    };

    // Slow object/font work must not outlive the caller's active session.
    let actor = service
        .authenticate(token)
        .await
        .map_err(|_| Failure(503, "document_unavailable"))?
        .ok_or(Failure(403, "document_unavailable"))?;
    if actor != initial_actor {
        return Err(Failure(403, "document_changed_or_revoked"));
    }
    let mut final_args = command.args.clone();
    match command.receipt.as_str() {
        "retained" => final_args["p_record_access"] = Value::Bool(true),
        "submission" => final_args["p_record"] = Value::Bool(true),
        _ => {}
    }
    let final_facts = service
        .rpc(token, &command.name, &final_args)
        .await
        .map_err(|_| Failure(403, "document_changed_or_revoked"))?;
    if final_facts != first {
        return Err(Failure(403, "document_changed_or_revoked"));
    }
    if let Some(resource) = command.journal.as_deref() {
        if !uuid(&actor) || !uuid(resource) {
            return Err(Failure(503, "document_unavailable"));
        }
        service
            .record_download(&actor, resource)
            .await
            .map_err(|_| Failure(503, "document_unavailable"))?;
        if service
            .authenticate(token)
            .await
            .map_err(|_| Failure(503, "document_unavailable"))?
            .as_deref()
            != Some(actor.as_str())
        {
            return Err(Failure(403, "document_changed_or_revoked"));
        }
        let current = service
            .rpc(token, &command.name, &command.args)
            .await
            .map_err(|_| Failure(403, "document_changed_or_revoked"))?;
        if current != first {
            return Err(Failure(403, "document_changed_or_revoked"));
        }
    }
    Ok((bytes, mime, filename))
}

fn sanitize_filename(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .take(120)
        .collect()
}

fn digest(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn error_response(status: u16, error: &str) -> Response {
    luminovia_domain::problem::ApiError::from_slug(
        StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
        error,
    )
    .into_response()
}

fn file_response(bytes: Vec<u8>, mime: &str, filename: &str) -> Response {
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();

    if let Ok(value) = HeaderValue::from_str(mime) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_download_response_sets_sandbox_csp() {
        let resp = file_response(b"%PDF-1.7".to_vec(), "application/pdf", "test.pdf");
        assert_eq!(
            resp.headers().get(header::CONTENT_SECURITY_POLICY),
            Some(&HeaderValue::from_static("default-src 'none'; sandbox"))
        );
        assert_eq!(
            resp.headers().get(header::CONTENT_TYPE),
            Some(&HeaderValue::from_static("application/pdf"))
        );
    }
}
