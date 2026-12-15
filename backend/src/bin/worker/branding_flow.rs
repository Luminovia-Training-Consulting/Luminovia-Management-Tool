//! The caller and expected version are checked on both sides of the upload.
//! Only the platform worker can publish the validated raster.
use super::{branding_http::Service, document_session::uuid};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use hyper::body::Incoming;
use serde_json::{Value, json};

type Failure = (u16, &'static str);
const UNAVAILABLE: Failure = (503, "upload_failed");
fn failure(code: u16, logo: bool) -> Failure {
    match code {
        409 => (409, if logo { "logo_changed" } else { "icon_changed" }),
        401 => (401, "authentication_required"),
        403 => (403, "access_denied"),
        _ => UNAVAILABLE,
    }
}
async fn authorize(
    service: &Service,
    token: &str,
    logo: bool,
    version: i32,
) -> Result<String, Failure> {
    let mut url = service.root.clone();
    let rpc = if logo {
        "check_academy_logo_write"
    } else {
        "check_academy_pwa_icon_write"
    };
    url.set_path(&format!("/backend/rest/v1/rpc/{rpc}"));
    let result = super::site::post_bounded(
        &service.client,
        &url,
        token,
        &json!({"p_expected_version":version,"p_include_actor":true}),
        128,
    )
    .await
    .map_err(|code| failure(code, logo))?;
    result
        .as_str()
        .filter(|s| uuid(s))
        .map(str::to_owned)
        .ok_or(UNAVAILABLE)
}
async fn publish(
    service: &Service,
    token: &str,
    logo: bool,
    version: i32,
    content_type: &str,
    body: Incoming,
) -> Result<Value, Failure> {
    let actor = authorize(service, token, logo, version).await?;
    let mut payload = super::branding_input::parse(body, content_type, logo).await?;
    if authorize(service, token, logo, version).await? != actor {
        return Err((403, "access_denied"));
    }
    payload["p_actor"] = json!(actor);
    payload["p_expected_version"] = json!(version);
    let name = if logo {
        "publish_academy_scanned_logo"
    } else {
        "publish_academy_scanned_pwa_icon"
    };
    let bytes = serde_json::to_vec(&payload).map_err(|_| UNAVAILABLE)?;
    drop(payload);
    service.worker.call(name, &bytes).await.map_err(|code| {
        failure(
            match code {
                "PT409" => 409,
                "42501" => 403,
                _ => 503,
            },
            logo,
        )
    })
}
pub(super) async fn handle(
    service: &Service,
    token: &str,
    logo: bool,
    version: i32,
    content_type: &str,
    body: Incoming,
) -> Response {
    match publish(service, token, logo, version, content_type, body).await {
        Ok(data) => Json(data).into_response(),
        Err((code, message)) => (
            StatusCode::from_u16(code).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
            Json(json!({"error":message})),
        )
            .into_response(),
    }
}
