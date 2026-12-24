//! Native local handlers for `/functions/v1/mail-admin` and `/functions/v1/website-enquiries`.

use super::{
    GatewayState, bearer_token, cors_headers, empty_response, error_response, is_json_content_type,
    json_response, secure_headers,
};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use luminovia_backend::invoice_repository::identity_worker::MailCheck;
use luminovia_backend::website_enquiry_http::{self, ReceiveError, ReceiveResult};
use serde_json::{Value, json};
use std::sync::Arc;

pub async fn handle_mail_admin(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let mut headers = match state.check_origin(request.headers(), false) {
        Ok(Some(origin)) => cors_headers(&origin, "GET, POST, OPTIONS", None),
        Ok(None) => HeaderMap::new(),
        Err(()) => {
            return error_response(
                StatusCode::FORBIDDEN,
                "origin_not_allowed",
                HeaderMap::new(),
            );
        }
    };
    secure_headers(&mut headers, None);

    let method = request.method().clone();
    if method == Method::OPTIONS {
        return empty_response(StatusCode::NO_CONTENT, headers);
    }
    if !matches!(method, Method::GET | Method::POST) {
        headers.insert(
            header::ALLOW,
            HeaderValue::from_static("GET, POST, OPTIONS"),
        );
        return error_response(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            headers,
        );
    }
    let Some(bearer) = bearer_token(request.headers()).map(str::to_owned) else {
        return error_response(StatusCode::UNAUTHORIZED, "authentication_required", headers);
    };

    if method == Method::GET {
        match state
            .caller_rpc(&bearer, "get_mail_configuration", &json!({}))
            .await
        {
            Ok((200..=299, _)) => {}
            Ok((401, _)) | Err(401) => {
                return error_response(
                    StatusCode::UNAUTHORIZED,
                    "authentication_required",
                    headers,
                );
            }
            Ok((403, _)) | Err(403) => {
                return error_response(StatusCode::FORBIDDEN, "permission_denied", headers);
            }
            _ => {
                return error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "test_unavailable",
                    headers,
                );
            }
        }
        return json_response(
            StatusCode::OK,
            &json!({
                "relay_configured": false,
                "invitations_enabled": true,
            }),
            headers,
        );
    }

    if !is_json_content_type(request.headers()) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", headers);
    }
    let Ok(collected) = Limited::new(request.into_body(), 2048).collect().await else {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", headers);
    };
    let Some(check) = MailCheck::parse(&collected.to_bytes()) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", headers);
    };
    let protocol = match check {
        MailCheck::Imap => "imap",
        _ => "smtp",
    };
    match state
        .caller_rpc(
            &bearer,
            "queue_mail_connection_test",
            &json!({ "p_protocol": protocol }),
        )
        .await
    {
        Ok((200..=299, _)) => {
            error_response(StatusCode::SERVICE_UNAVAILABLE, "test_unavailable", headers)
        }
        Ok((401, _)) | Err(401) => {
            error_response(StatusCode::UNAUTHORIZED, "authentication_required", headers)
        }
        Ok((403, _)) | Err(403) => {
            error_response(StatusCode::FORBIDDEN, "permission_denied", headers)
        }
        _ => error_response(StatusCode::SERVICE_UNAVAILABLE, "test_unavailable", headers),
    }
}

pub async fn handle_website_enquiries(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let Some(config) = state.enquiry_config.clone() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "integration_unavailable",
            HeaderMap::new(),
        );
    };
    let state_clone = Arc::clone(&state);
    website_enquiry_http::handle_request(
        config,
        move |sender, submission_id, payload| {
            let state = Arc::clone(&state_clone);
            async move {
                let envelope = json!({
                    "p_sender_hash": sender,
                    "p_submission_id": submission_id,
                    "p_payload": payload,
                });
                match state
                    .service_rpc("receive_website_enquiry", &envelope)
                    .await
                {
                    Ok((200..=299, Value::String(id))) => ReceiveResult {
                        data: Some(id),
                        error: None,
                    },
                    Ok((200..=299, _)) => ReceiveResult {
                        data: None,
                        error: Some(ReceiveError {
                            code: Some("08006".to_owned()),
                            message: Some("integration_unavailable".to_owned()),
                        }),
                    },
                    Ok((_, body)) => ReceiveResult {
                        data: None,
                        error: Some(ReceiveError {
                            code: body.get("code").and_then(Value::as_str).map(str::to_owned),
                            message: body
                                .get("message")
                                .and_then(Value::as_str)
                                .map(str::to_owned),
                        }),
                    },
                    Err(_) => ReceiveResult {
                        data: None,
                        error: Some(ReceiveError {
                            code: Some("08006".to_owned()),
                            message: Some("integration_unavailable".to_owned()),
                        }),
                    },
                }
            }
        },
        request.map(Body::new),
    )
    .await
}
