use super::*;

#[test]
fn status_is_read_only_and_returns_only_runtime_flags() {
    assert_eq!(
        request::parse(&Method::GET, &HeaderMap::new(), b""),
        Some(Command::Status)
    );
    assert_eq!(
        status_flags(false, true),
        json!({"relay_configured":false,"invitations_enabled":true})
    );
    assert_eq!(database_error(ReadError::Denied), DENIED);
    assert_eq!(database_error(ReadError::Unavailable), UNAVAILABLE);
}

#[test]
fn mail_checks_require_one_json_content_type_and_bounded_body() {
    let mut headers = HeaderMap::new();
    let raw = br#"{"protocol":"smtp"}"#;
    assert_eq!(request::parse(&Method::POST, &headers, raw), None);
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("Application/JSON; charset=utf-8"),
    );
    let mut payload = raw.to_vec();
    payload.resize(2048, b' ');
    assert_eq!(
        request::parse(&Method::POST, &headers, &payload),
        Some(Command::Check(MailCheck::Smtp))
    );
    payload.push(b' ');
    assert_eq!(request::parse(&Method::POST, &headers, &payload), None);
    headers.append(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    assert_eq!(request::parse(&Method::POST, &headers, raw), None);
}

#[test]
fn only_explicit_smtp_delivery_uses_a_confirmed_address() {
    let address = Some("me+test@example.org");
    assert_eq!(recipient(MailCheck::SmtpToSelf, address), Ok(address));
    for command in [MailCheck::Smtp, MailCheck::Imap] {
        assert_eq!(recipient(command, address), Ok(None));
    }
    for invalid in [
        None,
        Some("user"),
        Some("test@example.org\r\nBcc: other@example.org"),
    ] {
        assert_eq!(
            recipient(MailCheck::SmtpToSelf, invalid),
            Err((StatusCode::BAD_REQUEST, "confirmed_email_required"))
        );
    }
}

#[test]
fn private_relay_diagnostics_are_never_returned() {
    for (status, code, expected) in [
        (
            "failed",
            "authentication_failed",
            Some("authentication_failed"),
        ),
        ("failed", "private-provider-password", None),
        ("succeeded", "timeout", None),
    ] {
        let bytes =
            serde_json::to_vec(&json!({"status":status,"error_code":code,"password":"secret"}))
                .unwrap();
        assert_eq!(
            relay::safe_reply(&bytes).unwrap(),
            json!({"status":status,"error_code":expected})
        );
    }
    assert!(relay::safe_reply(br#"{"status":"unknown"}"#).is_err());
}

#[tokio::test]
async fn origin_and_credentials_are_checked_before_any_queue_or_auth_operation() {
    let origin = HeaderValue::from_static("https://cms.example.org");
    let mut headers = HeaderMap::new();
    headers.insert(header::ORIGIN, origin.clone());
    let request = async |method: Method, headers: &HeaderMap| {
        respond(
            &origin,
            &method,
            headers,
            br#"{"protocol":"smtp"}"#,
            async |_, _| panic!("unexpected dispatch"),
        )
        .await
    };
    let reply = request(Method::OPTIONS, &headers).await;
    assert_eq!(reply.status(), StatusCode::NO_CONTENT);
    assert_eq!(reply.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], origin);
    assert_eq!(reply.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        request(Method::GET, &headers).await.status(),
        StatusCode::UNAUTHORIZED
    );
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer 12345678901234567890"),
    );
    assert_eq!(
        request(Method::POST, &headers).await.status(),
        StatusCode::BAD_REQUEST
    );
    let response = respond(
        &origin,
        &Method::GET,
        &headers,
        b"",
        async |bearer, command| {
            assert_eq!(command, Command::Status);
            assert!(bearer.is_sensitive());
            Err(DENIED)
        },
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    headers.append(header::ORIGIN, origin.clone());
    assert_eq!(
        request(Method::OPTIONS, &headers).await.status(),
        StatusCode::FORBIDDEN
    );
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://other.example.org"),
    );
    let reply = request(Method::GET, &headers).await;
    assert_eq!(reply.status(), StatusCode::FORBIDDEN);
    assert!(
        !reply
            .headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
    );
}
