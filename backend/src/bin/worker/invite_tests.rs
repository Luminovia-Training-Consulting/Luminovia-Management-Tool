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
