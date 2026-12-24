//! Native lecturer invitation HTTP ingress. The caller session remains on the
//! authenticated Rust API boundary; only the delivery worker uses admin Auth.
use super::http_common::{self, bearer_token, is_json_content_type, single_header};
use super::{
    invite_auth::{InviteAuth, InviteError},
    invite_store::InviteStore,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use luminovia_backend::problem::ApiError;
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::{net::UnixStream, sync::Semaphore};

const ROUTE: &str = "/functions/v1/invite-lecturer";
const MAX_BODY: usize = 2048;

pub(super) async fn serve(
    stream: UnixStream,
    store: Arc<InviteStore>,
    auth: Arc<InviteAuth>,
    delivery: Arc<Semaphore>,
    enabled: bool,
    accounts: bool,
) {
    let service = service_fn(move |request| {
        let store = store.clone();
        let auth = auth.clone();
        let delivery = delivery.clone();
        async move {
            Ok::<_, io::Error>(handle(request, store, auth, delivery, enabled, accounts).await)
        }
    });
    let mut connection = http1::Builder::new();
    connection.keep_alive(false);
    let _ = connection
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

async fn handle(
    request: Request<Incoming>,
    store: Arc<InviteStore>,
    auth: Arc<InviteAuth>,
    delivery: Arc<Semaphore>,
    enabled: bool,
    accounts: bool,
) -> Response<Full<Bytes>> {
    let account_path = accounts
        .then(|| {
            request
                .uri()
                .path()
                .strip_prefix("/functions/v1/accounts/v1/")
        })
        .flatten()
        .map(str::to_owned);
    if request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || (account_path.is_none() && request.uri().path() != ROUTE)
    {
        return reply(StatusCode::NOT_FOUND, "not_found", None);
    }
    let headers = request.headers();
    let origin = single_header(headers, "origin");
    let allowed_origin = origin.filter(|value| *value == store.origin());
    if allowed_origin.is_none() && (account_path.is_none() || headers.contains_key("origin")) {
        return reply(StatusCode::FORBIDDEN, "origin_not_allowed", None);
    }
    let mut response_headers = allowed_origin
        .map(|origin| http_common::cors_headers(origin, "POST, OPTIONS", None))
        .unwrap_or_default();
    response_headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response_headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    match request.method().as_str() {
        "OPTIONS" => {
            return http_common::full_response(
                StatusCode::NO_CONTENT,
                Bytes::new(),
                response_headers,
            );
        }
        "POST" => {}
        _ => {
            response_headers.insert(header::ALLOW, HeaderValue::from_static("POST, OPTIONS"));
            return http_common::problem_full_response(
                &ApiError::from_slug(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"),
                response_headers,
            );
        }
    }
    if !enabled && account_path.is_none() {
        return http_common::problem_full_response(
            &ApiError::from_slug(StatusCode::SERVICE_UNAVAILABLE, "invitations_disabled"),
            response_headers,
        );
    }
    let Some(bearer) = bearer_token(headers).map(str::to_owned) else {
        return http_common::problem_full_response(
            &ApiError::from_slug(StatusCode::UNAUTHORIZED, "authentication_required"),
            response_headers,
        );
    };
    if let Some(path) = account_path {
        let media = is_json_content_type(headers);
        let fail = |code, error: &str| {
            http_common::problem_full_response(
                &ApiError::from_slug(code, error),
                response_headers.clone(),
            )
        };
        if !media {
            return fail(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required");
        }
        let bytes = match Limited::new(request.into_body(), 16384).collect().await {
            Ok(data) => data.to_bytes(),
            Err(_) => return fail(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"),
        };
        let Ok(input) = serde_json::from_slice::<Value>(&bytes) else {
            return fail(StatusCode::BAD_REQUEST, "invalid_request");
        };
        let Ok(permit) = delivery.try_acquire_owned() else {
            return fail(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
        };
        let task = tokio::spawn(async move {
            let _slot = permit;
            dispatch_account(&store, &auth, &bearer, &input, &path, enabled).await
        });
        let Ok((code, data)) = task.await else {
            return fail(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
        };
        return respond_value(
            StatusCode::from_u16(code).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
            &data,
            response_headers,
        );
    }
    match store.can_invite(&bearer).await {
        Ok(true) => {}
        Ok(false) | Err(401 | 403) => {
            return http_common::problem_full_response(
                &ApiError::from_slug(StatusCode::FORBIDDEN, "permission_required"),
                response_headers,
            );
        }
        Err(_) => {
            return http_common::problem_full_response(
                &ApiError::from_slug(StatusCode::SERVICE_UNAVAILABLE, "invitation_unavailable"),
                response_headers,
            );
        }
    };
    let bytes = match Limited::new(request.into_body(), MAX_BODY).collect().await {
        Ok(body) => body.to_bytes(),
        Err(_) => {
            return http_common::problem_full_response(
                &ApiError::from_slug(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"),
                response_headers,
            );
        }
    };
    let Ok(input) = serde_json::from_slice::<Value>(&bytes) else {
        return http_common::problem_full_response(
            &ApiError::from_slug(StatusCode::BAD_REQUEST, "invalid_request"),
            response_headers,
        );
    };
    let Some(input) = super::account_invite::normalized("lecturer", &input) else {
        return http_common::problem_full_response(
            &ApiError::from_slug(StatusCode::BAD_REQUEST, "invalid_request"),
            response_headers,
        );
    };
    let Ok(permit) = delivery.try_acquire_owned() else {
        return http_common::problem_full_response(
            &ApiError::from_slug(StatusCode::SERVICE_UNAVAILABLE, "invitation_unavailable"),
            response_headers,
        );
    };
    // A disconnected browser must not strand an already committed reservation.
    // Keep the entire sequence in a bounded task before issuing the first write.
    let task = tokio::spawn(async move {
        let _slot = permit;
        reserve_and_send(&store, &auth, &bearer, &input).await
    });
    let (status, body) = task.await.ok().and_then(Result::ok).unwrap_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error":"invitation_unavailable"}),
        )
    });
    respond_value(status, &body, response_headers)
}

#[derive(serde::Deserialize)]
struct Reservation {
    http: u16,
    body: Value,
    delivery: Option<Delivery>,
}

#[derive(serde::Deserialize)]
struct Delivery {
    idempotency_key: String,
    email: String,
    display_name: String,
}

async fn reserve_and_send(
    store: &InviteStore,
    auth: &InviteAuth,
    bearer: &str,
    input: &Value,
) -> Result<(StatusCode, Value), ()> {
    deliver(
        store.reserve(bearer, input).await,
        input,
        async |email| auth.invite(email).await,
        async |sent, args| store.complete(sent, args).await,
    )
    .await
}

// A fresh reservation is the only result that can authorize a send. Never
// forward arbitrary internal reservation fields to the browser.
async fn deliver(
    plan: Result<Value, u16>,
    input: &Value,
    send: impl AsyncFnOnce(&str) -> Result<String, InviteError>,
    complete: impl AsyncFnOnce(bool, &Value) -> Result<(), u16>,
) -> Result<(StatusCode, Value), ()> {
    let plan = match plan {
        Ok(plan) => plan,
        Err(401 | 403) => {
            return Ok((
                StatusCode::FORBIDDEN,
                json!({"error":"permission_required"}),
            ));
        }
        Err(_) => return Err(()),
    };
    let Reservation {
        http,
        body,
        delivery,
    } = serde_json::from_value(plan).map_err(|_| ())?;
    if http == 400 && body["error"] == "invalid_request" && delivery.is_none() {
        return Ok((StatusCode::BAD_REQUEST, json!({"error":"invalid_request"})));
    }
    let status = body["status"].as_str().ok_or(())?;
    match (http, status) {
        (200, "reserved") => {}
        (200, "already_sent" | "in_progress" | "failed")
        | (409, "idempotency_conflict")
        | (429, "throttled")
            if delivery.is_none() =>
        {
            let mut result = json!({"status":status});
            if let Some(id) = body.get("invitation_id") {
                result["invitation_id"] = json!(id.as_str().filter(|v| super::uuid(v)).ok_or(())?);
            }
            return Ok((StatusCode::from_u16(http).map_err(|_| ())?, result));
        }
        _ => return Err(()),
    }
    let id = body["invitation_id"]
        .as_str()
        .filter(|v| super::uuid(v))
        .ok_or(())?;
    let delivery = delivery.ok_or(())?;
    if input["email"] != delivery.email
        || input["display_name"] != delivery.display_name
        || input["idempotency_key"] != delivery.idempotency_key
    {
        return Err(());
    }
    let (sent, args) = match send(&delivery.email).await {
        Ok(user_id) => (
            true,
            json!({"p_invitation_id":id,"p_user_id":user_id,"p_display_name":delivery.display_name,"p_success":true}),
        ),
        Err(error) => (
            false,
            json!({"p_invitation_id":id,"p_definite_rejection":matches!(error,InviteError::Rejected)}),
        ),
    };
    complete(sent, &args).await.map_err(|_| ())?;
    let (status, state) = if sent {
        (StatusCode::OK, "sent")
    } else {
        (StatusCode::BAD_GATEWAY, "failed")
    };
    Ok((status, json!({"status":state,"invitation_id":id})))
}

fn reply(status: StatusCode, error: &str, headers: Option<HeaderMap>) -> Response<Full<Bytes>> {
    http_common::problem_full_response(
        &ApiError::from_slug(status, error),
        headers.unwrap_or_default(),
    )
}

fn respond_value(status: StatusCode, value: &Value, headers: HeaderMap) -> Response<Full<Bytes>> {
    if (status.is_client_error() || status.is_server_error())
        && value.as_object().is_some_and(|obj| obj.len() == 1)
        && let Some(slug) = value.get("error").and_then(Value::as_str)
    {
        return http_common::problem_full_response(&ApiError::from_slug(status, slug), headers);
    }
    http_common::json_response(status, value, headers)
}

async fn dispatch_account(
    store: &InviteStore,
    auth: &InviteAuth,
    token: &str,
    input: &Value,
    path: &str,
    enabled: bool,
) -> (u16, Value) {
    let parts = path.split('/').collect::<Vec<_>>();
    match parts.as_slice() {
        ["academy", kind @ ("users" | "company-invitations")] => {
            return super::academy_invite::handle(
                store,
                auth,
                token,
                input,
                *kind == "company-invitations",
                None,
                enabled,
            )
            .await;
        }
        ["academy", "invitations", id, "retry"] => {
            return super::academy_invite::handle(
                store,
                auth,
                token,
                input,
                false,
                Some(id),
                enabled,
            )
            .await;
        }
        ["users"] if store.creation_enabled() => {}
        ["invitations"] | ["company-participant-invitations"] | ["invitations", _, "retry"] => {}
        _ => return (404, json!({"error":"not_found"})),
    }
    match store.rpc(token, "account_me", &json!({})).await {
        Ok(v) if v.is_object() => {}
        Err(401 | 403) | Ok(_) => return (401, json!({"error":"authentication_required"})),
        Err(_) => return (503, json!({"error":"service_unavailable"})),
    }
    if path == "users" {
        return super::account_create::handle(store, auth, token, input).await;
    }
    if !enabled {
        return (503, json!({"error":"invitations_disabled"}));
    }
    if path == "company-participant-invitations" {
        super::company_invite::handle(store, auth, token, input).await
    } else {
        super::account_invite::handle(store, auth, token, input, parts.get(1).copied()).await
    }
}

#[cfg(test)]
mod tests {
    use super::super::account_invite::normalized;
    use super::*;

    const KEY: &str = "11111111-1111-4111-8111-111111111111";
    const ID: &str = "22222222-2222-4222-8222-222222222222";
    const USER: &str = "33333333-3333-4333-8333-333333333333";

    fn input() -> Value {
        normalized(
            "lecturer",
            &json!({
                "email":" LECTURER@Example.test ","display_name":" Ada ","idempotency_key":KEY
            }),
        )
        .unwrap()
    }
    fn reserved() -> Value {
        json!({"http":200,"body":{"status":"reserved","invitation_id":ID},"delivery":input()})
    }

    #[test]
    fn lecturer_fields_are_normalized_without_role_or_organisation_overrides() {
        assert_eq!(
            input(),
            json!({"email":"lecturer@example.test","display_name":"Ada","idempotency_key":KEY})
        );
        for (field, value) in [
            ("role", "admin"),
            ("organisation_id", ID),
            ("idempotency_key", "bad"),
            ("email", "invalid"),
        ] {
            let mut candidate = input();
            candidate[field] = json!(value);
            assert!(normalized("lecturer", &candidate).is_none());
        }
    }

    #[tokio::test]
    async fn retries_and_denials_never_send_or_disclose_delivery_metadata() {
        for (code, status) in [
            (200, "already_sent"),
            (200, "in_progress"),
            (200, "failed"),
            (409, "idempotency_conflict"),
            (429, "throttled"),
        ] {
            let result=deliver(Ok(json!({"http":code,"body":{"status":status,"invitation_id":ID,"email":"sensitive"}})),
            &input(),async |_| panic!("sent twice"),async |_,_| panic!("completed twice")).await.unwrap();
            assert_eq!(result.0.as_u16(), code);
            assert_eq!(result.1, json!({"status":status,"invitation_id":ID}));
        }
        for error in [401, 403] {
            let result = deliver(
                Err(error),
                &input(),
                async |_| panic!("sent"),
                async |_, _| panic!("completed"),
            )
            .await
            .unwrap();
            assert_eq!(result.0, StatusCode::FORBIDDEN);
        }
    }

    #[tokio::test]
    async fn inconsistent_reservation_cannot_trigger_email() {
        for (pointer, value) in [
            ("/delivery/email", json!("different@example.test")),
            ("/delivery/idempotency_key", json!(ID)),
            ("/delivery/display_name", json!("Another recipient")),
            ("/body/invitation_id", json!("invalid")),
            ("/http", json!(409)),
            ("/body/status", json!("already_sent")),
            ("/delivery", Value::Null),
        ] {
            let mut result = reserved();
            *result.pointer_mut(pointer).unwrap() = value;
            assert!(
                deliver(
                    Ok(result),
                    &input(),
                    async |_| panic!("sent"),
                    async |_, _| panic!("completed")
                )
                .await
                .is_err()
            );
        }
    }

    #[tokio::test]
    async fn sent_requires_a_durable_receipt_and_failures_preserve_uncertainty() {
        for outcome in [
            Ok(USER.to_owned()),
            Err(InviteError::Rejected),
            Err(InviteError::Uncertain),
        ] {
            for receipt in [Ok(()), Err(503)] {
                let mut completed = false;
                let response = deliver(
                    Ok(reserved()),
                    &input(),
                    async |email| {
                        assert_eq!(email, "lecturer@example.test");
                        outcome.clone()
                    },
                    async |sent, args| {
                        assert_eq!(sent, outcome.is_ok());
                        assert_eq!(args["p_invitation_id"], ID);
                        if sent {
                            assert_eq!(args["p_user_id"], USER);
                            assert_eq!(args["p_display_name"], "Ada");
                            assert_eq!(args["p_success"], true);
                        } else {
                            assert_eq!(
                                args["p_definite_rejection"],
                                outcome == Err(InviteError::Rejected)
                            );
                            assert!(args.get("p_user_id").is_none());
                        }
                        completed = true;
                        receipt
                    },
                )
                .await;
                assert!(completed);
                if receipt.is_err() {
                    assert!(response.is_err());
                    continue;
                }
                let (http, body) = response.unwrap();
                assert_eq!(
                    http,
                    if outcome.is_ok() {
                        StatusCode::OK
                    } else {
                        StatusCode::BAD_GATEWAY
                    }
                );
                assert_eq!(
                    body["status"],
                    if outcome.is_ok() { "sent" } else { "failed" }
                );
            }
        }
    }

    // Real HTTP ingress on an owned Unix socket. The only permitted upstream
    // request in these cases is a single caller-scoped permissions read.
    async fn request(
        method: &str,
        origin: &str,
        authorization: &str,
        enabled: bool,
        body: &str,
        permissions: Option<&'static str>,
    ) -> String {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let root: reqwest::Url = format!("http://{}/", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let (mut client, server) = UnixStream::pair().unwrap();
        let task = tokio::spawn(serve(
            server,
            Arc::new(InviteStore::fixture(root.clone())),
            Arc::new(InviteAuth::fixture(root)),
            Arc::new(Semaphore::new(1)),
            enabled,
            false,
        ));
        let payload = format!(
            "{method} {ROUTE} HTTP/1.1\r\nHost: portal.example.test\r\nOrigin: {origin}\r\n{authorization}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        client.write_all(payload.as_bytes()).await.unwrap();
        if let Some(grants) = permissions {
            let (mut peer, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            while !bytes.ends_with(b"\r\n\r\n") {
                assert!(bytes.len() < 4096);
                bytes.push(peer.read_u8().await.unwrap());
            }
            let headers = String::from_utf8(bytes).unwrap().to_ascii_lowercase();
            assert!(headers.starts_with("post /backend/rest/v1/rpc/get_my_permissions http/1.1"));
            assert!(headers.contains("\r\nauthorization: bearer test\r\n"));
            let mut args = [0; 2];
            peer.read_exact(&mut args).await.unwrap();
            assert_eq!(&args, b"{}");
            peer.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{grants}",
                    grants.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        }
        let mut reply = String::new();
        tokio::select! {
            result=client.read_to_string(&mut reply)=>{result.unwrap();},
            _=listener.accept()=>panic!("unexpected reservation or mail request"),
        }
        task.await.unwrap();
        reply.to_ascii_lowercase()
    }

    #[tokio::test]
    async fn ingress_checks_origin_credentials_permissions_and_size_before_reservation() {
        const SITE: &str = "https://portal.example.test";
        const TOKEN: &str = "Authorization: Bearer test\r\n";
        const GRANTS: Option<&str> = Some(r#"["users.manage"]"#);
        let valid = input().to_string();
        let large = "x".repeat(MAX_BODY + 1);
        for (method, origin, auth, enabled, body, permissions, status) in [
            (
                "POST",
                "https://foreign.example.test",
                TOKEN,
                true,
                &*valid,
                None,
                403,
            ),
            (
                "OPTIONS",
                "https://foreign.example.test",
                "",
                true,
                "",
                None,
                403,
            ),
            ("OPTIONS", SITE, "", true, "", None, 204),
            ("POST", SITE, "", true, &valid, None, 401),
            (
                "POST",
                SITE,
                "Authorization: Bearer sb_secret_fixture\r\n",
                true,
                &valid,
                None,
                401,
            ),
            ("POST", SITE, TOKEN, false, &valid, None, 503),
            ("POST", SITE, TOKEN, true, &valid, Some("[]"), 403),
            (
                "POST",
                SITE,
                TOKEN,
                true,
                &valid,
                Some(r#"["users.manage",1]"#),
                503,
            ),
            ("POST", SITE, TOKEN, true, &large, GRANTS, 413),
            (
                "POST",
                SITE,
                TOKEN,
                true,
                r#"{"role":"admin"}"#,
                GRANTS,
                400,
            ),
            ("POST", SITE, TOKEN, true, "{", GRANTS, 400),
        ] {
            let response = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                request(method, origin, auth, enabled, body, permissions),
            )
            .await
            .unwrap();
            assert!(
                response.starts_with(&format!("http/1.1 {status} ")),
                "{response}"
            );
            assert_eq!(
                response.contains("access-control-allow-origin: https://portal.example.test"),
                origin == SITE
            );
        }
    }

    #[tokio::test]
    async fn auth_callback_and_retry_classification_follow_the_actual_auth_reply() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        for (status, body, expected) in [
            (200, json!({"id":USER}), Ok(USER.to_owned())),
            (200, json!({"id":"invalid"}), Err(InviteError::Uncertain)),
            (
                422,
                json!({"error_code":"email_address_invalid"}),
                Err(InviteError::Rejected),
            ),
            (
                429,
                json!({"code":"over_email_send_rate_limit"}),
                Err(InviteError::Rejected),
            ),
            (
                500,
                json!({"code":"email_address_invalid"}),
                Err(InviteError::Uncertain),
            ),
            (429, json!({"code":"unknown"}), Err(InviteError::Uncertain)),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let host = listener.local_addr().unwrap();
            let auth = InviteAuth::fixture(format!("http://{host}/").parse().unwrap());
            let peer = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut headers = Vec::new();
                while !headers.ends_with(b"\r\n\r\n") {
                    assert!(headers.len() < 4096);
                    headers.push(socket.read_u8().await.unwrap());
                }
                let request = String::from_utf8(headers).unwrap();
                let path = request.split_whitespace().nth(1).unwrap();
                let url = reqwest::Url::parse(&format!("http://{host}{path}")).unwrap();
                assert_eq!(url.path(), "/backend/auth/v1/invite");
                assert_eq!(
                    url.query_pairs().collect::<Vec<_>>(),
                    [(
                        "redirect_to".into(),
                        format!("http://{host}/auth/callback").into()
                    )]
                );
                let payload = br#"{"email":"lecturer@example.test"}"#;
                let mut data = vec![0; payload.len()];
                socket.read_exact(&mut data).await.unwrap();
                assert_eq!(&data[..], &payload[..]);
                let body = body.to_string();
                socket.write_all(format!("HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            });
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                auth.invite("lecturer@example.test"),
            )
            .await
            .unwrap();
            peer.await.unwrap();
            assert_eq!(result, expected);
        }
    }
}
