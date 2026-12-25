//! Local gateway handler for `/functions/v1/course-documents`.
//!
//! Mirrors `worker/document_flow.rs` and `worker/document_render.rs` while
//! reusing `luminovia_db::invoice_repository::file_worker` directly.

use super::{
    GatewayState, bearer_token, cors_headers, empty_response, error_response,
    invalid_transport_headers, is_json_content_type, is_uuid, secure_headers,
};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use luminovia_db::invoice_repository::file_worker::{
    self, DownloadPlan, PdfError, render_pdf_value,
};
use luminovia_domain::upload_policy::MAX_FILE_SIZE as MAX_STORED;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Semaphore;
use unicode_normalization::UnicodeNormalization;

const MAX_BODY: usize = 8192;
const MAX_PDF: usize = 5 * 1024 * 1024;
static PDF_SLOTS: Semaphore = Semaphore::const_new(2);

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
struct Plan {
    path: String,
    sha256: String,
    #[serde(rename = "exactSize")]
    exact_size: Option<usize>,
    mime: String,
    filename: String,
}

struct Failure(u16, &'static str);

pub async fn handle(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    if invalid_transport_headers(request.headers()) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", HeaderMap::new());
    }
    let Ok(Some(origin)) = state.check_origin(request.headers(), true) else {
        return error_response(
            StatusCode::FORBIDDEN,
            "origin_not_allowed",
            HeaderMap::new(),
        );
    };
    let mut cors = cors_headers(&origin, "POST, OPTIONS", Some("Content-Disposition"));
    match *request.method() {
        Method::OPTIONS => return empty_response(StatusCode::NO_CONTENT, cors),
        Method::POST => {}
        _ => {
            cors.insert(header::ALLOW, HeaderValue::from_static("POST, OPTIONS"));
            return error_response(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", cors);
        }
    }
    if request.uri().query().is_some_and(|q| !q.is_empty()) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", cors);
    }
    let Some(token) = bearer_token(request.headers()).map(str::to_owned) else {
        return error_response(StatusCode::UNAUTHORIZED, "authentication_required", cors);
    };
    if !is_json_content_type(request.headers()) {
        return error_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required", cors);
    }
    let Ok(collected) = Limited::new(request.into_body(), MAX_BODY).collect().await else {
        return error_response(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large", cors);
    };
    let Ok(body) = serde_json::from_slice::<Value>(&collected.to_bytes()) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", cors);
    };

    match flow(&state, &token, body).await {
        Ok((bytes, mime, filename)) => {
            let mut resp = Response::new(Body::from(bytes));
            *resp.status_mut() = StatusCode::OK;
            let mut headers = cors;
            if let Ok(value) = HeaderValue::from_str(&mime) {
                headers.insert(header::CONTENT_TYPE, value);
            }
            if let Ok(value) =
                HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            {
                headers.insert(header::CONTENT_DISPOSITION, value);
            }
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; sandbox"),
            );
            secure_headers(&mut headers, Some(&origin));
            *resp.headers_mut() = headers;
            resp
        }
        Err(Failure(status, error)) => error_response(
            StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
            error,
            cors,
        ),
    }
}

async fn flow(
    state: &GatewayState,
    token: &str,
    body: Value,
) -> Result<(Vec<u8>, String, String), Failure> {
    let Some(kind) = body.get("kind").and_then(Value::as_str) else {
        return Err(Failure(400, "invalid_request"));
    };
    let initial_actor = match state.authenticate(token).await {
        Ok(Some(actor)) => actor,
        Ok(None) => return Err(Failure(401, "authentication_required")),
        Err(()) => return Err(Failure(503, "document_unavailable")),
    };
    let command =
        file_worker::document_input_value(&body).ok_or(Failure(400, "invalid_request"))?;
    let command: Command =
        serde_json::from_value(command).map_err(|_| Failure(503, "document_unavailable"))?;
    if command.name.is_empty()
        || !command.args.is_object()
        || !matches!(command.delivery.as_str(), "storage" | "csv" | "pdf")
        || !matches!(command.receipt.as_str(), "none" | "submission" | "retained")
        || command.journal.as_deref().is_some_and(|id| !is_uuid(id))
        || command.render_lines != (command.args["p_render_lines"] == true)
    {
        return Err(Failure(503, "document_unavailable"));
    }
    let mut rpc_args = command.args.clone();
    if let Some(obj) = rpc_args.as_object_mut() {
        obj.remove("p_render_lines");
        obj.remove("p_render_locale");
        obj.remove("p_format");
    }
    let first = state
        .caller_rpc_ok(token, &command.name, &rpc_args)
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
            let plan = resolve_download_plan(state, &body, &first)
                .await
                .map_err(|_| Failure(503, "document_unavailable"))?
                .ok_or(Failure(403, "document_unavailable"))?;
            let plan: Plan =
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
            let bytes = super::files::download_verified_object(
                state,
                &plan.path,
                plan.exact_size.unwrap_or(MAX_STORED),
                plan.exact_size.is_some(),
                Some(&plan.sha256),
            )
            .await
            .map_err(|_| Failure(503, "document_integrity_failed"))?;
            (bytes, plan.mime, sanitize_filename(&plan.filename))
        }
        "csv" => {
            if first["report_scope"] != "session" {
                return Err(Failure(403, "document_unavailable"));
            }
            let csv = if let Some(existing) = first["csv"].as_str() {
                if !existing.starts_with('\u{feff}') || !digest(first["facts_sha256"].as_str()) {
                    return Err(Failure(403, "document_unavailable"));
                }
                existing.to_owned()
            } else {
                build_attendance_csv(&first).ok_or(Failure(503, "document_unavailable"))?
            };
            let id = body["id"]
                .as_str()
                .ok_or(Failure(403, "document_unavailable"))?;
            (
                csv.into_bytes(),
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
            let lines = compute_render_lines(render_kind, &first, locale)
                .ok_or(Failure(503, "document_unavailable"))?;
            let mut render_input = first.clone();
            render_input["render_lines"] =
                Value::Array(lines.into_iter().map(Value::String).collect());
            let payload = render_facts(render_kind, &render_input, brand, locale)
                .map_err(|_| Failure(503, "document_unavailable"))?;
            let permit =
                tokio::time::timeout(std::time::Duration::from_secs(15), PDF_SLOTS.acquire())
                    .await
                    .map_err(|_| Failure(503, "document_unavailable"))?
                    .map_err(|_| Failure(503, "document_unavailable"))?;
            let bytes = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                render_pdf_value(&payload).map_err(|error| match error {
                    PdfError::UnsupportedGlyph => 422u16,
                    PdfError::Unavailable => 503u16,
                })
            })
            .await
            .map_err(|_| Failure(503, "document_unavailable"))?
            .map_err(|code| match code {
                422 => Failure(422, "unsupported_glyph"),
                _ => Failure(503, "document_unavailable"),
            })?;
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

    let actor = state
        .authenticate(token)
        .await
        .map_err(|_| Failure(503, "document_unavailable"))?
        .ok_or(Failure(403, "document_unavailable"))?;
    if actor != initial_actor {
        return Err(Failure(403, "document_changed_or_revoked"));
    }
    let mut final_args = rpc_args.clone();
    match command.receipt.as_str() {
        "retained" => final_args["p_record_access"] = Value::Bool(true),
        "submission" => final_args["p_record"] = Value::Bool(true),
        _ => {}
    }
    let final_facts = state
        .caller_rpc_ok(token, &command.name, &final_args)
        .await
        .map_err(|_| Failure(403, "document_changed_or_revoked"))?;
    if final_facts != first {
        return Err(Failure(403, "document_changed_or_revoked"));
    }
    if let Some(resource) = command.journal.as_deref() {
        if !is_uuid(&actor) || !is_uuid(resource) {
            return Err(Failure(503, "document_unavailable"));
        }
        state
            .file_worker_call(
                "record_admin_file_download",
                &json!({"p_actor_id": actor, "p_resource_id": resource}),
            )
            .await
            .map_err(|_| Failure(503, "document_unavailable"))?;
        if state
            .authenticate(token)
            .await
            .map_err(|_| Failure(503, "document_unavailable"))?
            .as_deref()
            != Some(actor.as_str())
        {
            return Err(Failure(403, "document_changed_or_revoked"));
        }
        let current = state
            .caller_rpc_ok(token, &command.name, &rpc_args)
            .await
            .map_err(|_| Failure(403, "document_changed_or_revoked"))?;
        if current != first {
            return Err(Failure(403, "document_changed_or_revoked"));
        }
    }
    Ok((bytes, mime, filename))
}

fn compute_render_lines(
    render_kind: &str,
    facts: &Value,
    locale: Option<&str>,
) -> Option<Vec<String>> {
    use luminovia_domain::document_lines;
    match render_kind {
        "attendance" => document_lines::course(facts, false),
        "completion" => document_lines::course(facts, true),
        "earnings_statement" => {
            let hash = facts["hash"].as_str()?;
            Some(document_lines::statement(&facts["data"], hash))
        }
        "assignment_confirmation" => {
            let hash = facts["hash"].as_str()?;
            Some(document_lines::assignment(&facts["data"], hash, locale))
        }
        "qualification_passport" => {
            let hash = facts["hash"].as_str()?;
            document_lines::render_passport_lines(&facts["data"], hash)
        }
        _ => None,
    }
}

fn build_attendance_csv(facts: &Value) -> Option<String> {
    use luminovia_domain::attendance_csv::{
        AttendanceFacts, AttendancePerson, AttendanceReport, AttendanceSession,
        write_attendance_csv,
    };
    let session_facts = facts["sessions"]
        .as_array()
        .and_then(|v| (v.len() == 1).then(|| &v[0]))?;
    let session_id = session_facts["id"].as_str()?.to_owned();
    let roster = facts["roster"]
        .as_array()?
        .iter()
        .map(|person| {
            let fact = person["sessions"].as_array()?.first()?;
            if fact["session_id"].as_str() != Some(session_id.as_str()) {
                return None;
            }
            Some(AttendancePerson {
                user_id: person["user_id"].as_str()?.to_owned(),
                name: person["name"].as_str()?.to_owned(),
                attendance: AttendanceFacts {
                    status: fact["status"].as_str().map(str::to_owned),
                    arrival_at: fact["arrival_at"].as_str().map(str::to_owned),
                    departure_at: fact["departure_at"].as_str().map(str::to_owned),
                    minutes: fact["minutes"].as_i64(),
                },
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let report = AttendanceReport {
        course_id: facts["id"].as_str()?.to_owned(),
        course: facts["course"].as_str()?.to_owned(),
        time_zone: facts["time_zone"].as_str()?.to_owned(),
        session: AttendanceSession {
            id: session_id,
            starts_at: session_facts["starts_at"].as_str()?.to_owned(),
            ends_at: session_facts["ends_at"].as_str()?.to_owned(),
        },
        roster,
    };
    let mut bytes = Vec::new();
    write_attendance_csv(&report, &mut bytes).ok()?;
    String::from_utf8(bytes).ok()
}

async fn resolve_download_plan(
    state: &GatewayState,
    request: &Value,
    facts: &Value,
) -> Result<Option<Value>, ()> {
    let mut grant = json!({});
    for key in [
        "version_id",
        "sha256",
        "size_bytes",
        "object_path",
        "name",
        "mime_type",
    ] {
        if let Some(value) = facts.get(key) {
            grant[key] = value.clone();
        }
    }
    let plan = match DownloadPlan::prepare_values(request, &grant) {
        Ok(plan) => plan,
        Err(file_worker::WorkerError::Denied | file_worker::WorkerError::BadRequest) => {
            return Ok(None);
        }
        Err(_) => return Err(()),
    };
    if let Ok(metadata) = plan.direct() {
        return Ok(Some(metadata));
    }
    let kind = request
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let id = request
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| is_uuid(s))
        .ok_or(())?;
    let version_id = facts
        .get("version_id")
        .and_then(Value::as_str)
        .filter(|s| is_uuid(s))
        .ok_or(())?;
    let sha256 = facts
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|s| digest(Some(s)))
        .ok_or(())?;
    let path = match kind {
        "wiki_resource" => state
            .service_rpc_ok(
                "wiki_attachment_storage_path",
                &json!({"p_id": id, "p_version_id": version_id}),
            )
            .await
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned)),
        "participant_submission" => state
            .service_rpc_ok(
                "course_submission_storage_path",
                &json!({"p_run_id": id, "p_version_id": version_id}),
            )
            .await
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned)),
        "portfolio_evidence" => state
            .service_rpc_ok(
                "learning_file_storage_path",
                &json!({
                    "p_kind": "portfolio_evidence",
                    "p_version_id": version_id,
                    "p_sha256": sha256,
                    "p_run_id": Value::Null,
                    "p_round_number": Value::Null
                }),
            )
            .await
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned)),
        "retained_course_file" | "teaching_outline" => state
            .service_rest_get_one(
                "document_versions",
                &format!(
                    "select=object_path&id=eq.{version_id}&status=eq.clean&sha256=eq.{sha256}"
                ),
            )
            .await
            .ok()
            .flatten()
            .and_then(|row| {
                row.get("object_path")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            }),
        _ => None,
    };
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    let exact_size = if matches!(
        kind,
        "course_chat_attachment"
            | "retained_course_file"
            | "participant_submission"
            | "portfolio_evidence"
            | "teaching_outline"
    ) {
        facts.get("size_bytes").and_then(Value::as_u64)
    } else {
        None
    };
    Ok(Some(json!({
        "path": path,
        "sha256": sha256,
        "exactSize": exact_size,
        "mime": facts.get("mime_type").and_then(Value::as_str).unwrap_or("application/octet-stream"),
        "filename": facts.get("name").and_then(Value::as_str).unwrap_or("course-resource"),
    })))
}

fn render_facts(
    kind: &str,
    facts: &Value,
    brand: Option<Value>,
    locale: Option<&str>,
) -> Result<Value, u16> {
    let lines = facts
        .get("render_lines")
        .and_then(Value::as_array)
        .filter(|lines| !lines.is_empty() && lines.iter().all(Value::is_string))
        .ok_or(503u16)?;
    let mut payload = json!({"kind": kind, "render_lines": lines});
    let passport = if kind == "qualification_passport" {
        Some(facts.get("data").and_then(Value::as_object).ok_or(503u16)?)
    } else {
        None
    };
    if let Some(data) = passport {
        let loc = data.get("locale").and_then(Value::as_str).ok_or(503u16)?;
        if !matches!(loc, "en" | "de") {
            return Err(503);
        }
        payload["locale"] = json!(loc);
    } else if let Some(value @ ("de" | "en")) = locale {
        payload["locale"] = json!(value);
    }
    if let Some(brand) = brand {
        payload["academy_pdf_brand"] = brand;
    }
    let issued = if let Some(data) = passport {
        facts
            .get("issued_at")
            .filter(|value| !value.is_null())
            .or_else(|| data.get("issued_at"))
    } else {
        facts.get("issued_at")
    };
    if let Some(issued) = issued {
        if !issued.is_string() {
            return Err(503);
        }
        payload["issued_at"] = issued.clone();
    }
    Ok(payload)
}

fn academy_pdf_brand(kind: &str, facts: &Value) -> Result<Option<Value>, u16> {
    if !matches!(kind, "attendance" | "completion") {
        return Ok(None);
    }
    let Some(value) = facts.get("academy_pdf_brand") else {
        return Ok(None);
    };
    let brand = value.as_object().ok_or(503u16)?;
    if brand.len() != 3
        || brand
            .keys()
            .any(|key| !matches!(key.as_str(), "name" | "short_name" | "theme_color"))
    {
        return Err(503);
    }
    let name = safe_text(brand.get("name").and_then(Value::as_str).ok_or(503u16)?, 72)?;
    let short_name = safe_text(
        brand
            .get("short_name")
            .and_then(Value::as_str)
            .ok_or(503u16)?,
        20,
    )?;
    let color = brand
        .get("theme_color")
        .and_then(Value::as_str)
        .filter(|color| {
            color.len() == 7
                && color.starts_with('#')
                && color[1..]
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
        .ok_or(503u16)?;
    Ok(Some(json!({
        "name": name,
        "short_name": short_name,
        "theme_color": color,
    })))
}

fn safe_text(value: &str, limit: usize) -> Result<String, u16> {
    let is_trim = |ch: char| ch.is_whitespace() || ch == '\u{feff}';
    if value.is_empty()
        || value.chars().count() > limit
        || value.chars().next().is_some_and(is_trim)
        || value.chars().next_back().is_some_and(is_trim)
        || value
            .chars()
            .any(|ch| ch.is_control() || is_format(ch) || matches!(ch, '<' | '>'))
    {
        return Err(503);
    }
    Ok(value.nfc().collect())
}

fn is_format(ch: char) -> bool {
    matches!(
        ch as u32,
        0x00ad | 0x0600..=0x0605 | 0x061c | 0x06dd | 0x070f | 0x0890..=0x0891
            | 0x08e2 | 0x180e | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x2064
            | 0x2066..=0x206f | 0xfeff | 0xfff9..=0xfffb | 0x110bd | 0x110cd
            | 0x13430..=0x1343f | 0x1bca0..=0x1bca3 | 0x1d173..=0x1d17a | 0xe0001
            | 0xe0020..=0xe007f
    )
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
