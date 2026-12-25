use super::*;
#[test]
fn approved_origin_is_exact() {
    assert!(approved("https://cms.luminovia.org"));
    for x in [
        "http://cms.luminovia.org",
        "https://portal.luminovia.org",
        "https://cms.luminovia.org/",
        "https://cms.luminovia.org/?x=1",
    ] {
        assert!(!approved(x));
    }
}
#[test]
fn frontend_module_is_bounded_and_same_origin() {
    let h = br#"<title>Luminovia</title><div id="__nuxt" class="isolate"></div><script type="module" src="/assets/app-123.js"></script>"#;
    assert_eq!(
        content::frontend("text/html; charset=utf-8", h).as_deref(),
        Some("/assets/app-123.js")
    );
    for bad in [
        b"<html></html>".as_slice(),
        b"<title>Luminovia Portal</title><div id=\"root\"></div><script type=\"module\" src=\"/assets/a.js\"></script>",
        b"<title>Luminovia</title><div id=\"__nuxt\"></div><script type=\"module\" src=\"https://wrong.invalid/a.js\"></script>",
        b"<title>Luminovia</title><div id=\"__nuxt\"></div><script data-type=\"module\" src=\"/assets/a.js\"></script>",
    ] {
        assert!(content::frontend("text/html", bad).is_none());
    }
    assert!(content::frontend("text/html", &vec![b'a'; 65537]).is_none());
}
#[test]
fn jwks_rejects_private_and_malformed_keys() {
    let public = br#"{"keys":[{"kty":"EC","crv":"P-256","x":"x","y":"y"}]}"#;
    assert!(content::jwks("application/json", public));
    assert!(!content::jwks("text/html", public));
    assert!(!content::jwks(
        "application/json",
        br#"{"keys":[{"kty":"EC","x":"x","y":"y","d":"secret"}]}"#
    ));
    assert!(!content::jwks("application/json", br#"{"keys":[]}"#));
}
#[test]
fn javascript_mime_is_strict() {
    assert!(content::javascript("text/javascript; charset=utf-8"));
    assert!(content::javascript("application/ecmascript"));
    assert!(!content::javascript("text/html"));
}

#[test]
fn requests_are_limited_to_the_expected_public_paths() {
    let result = probe(|path, head, _| {
        let (mime, body) = match (path, head) {
            ("/", false) => (
                "text/html",
                r#"<title>Luminovia</title><div id="__nuxt" class="isolate"></div><script type="module" src="/assets/main.js"></script>"#,
            ),
            ("/assets/main.js", true) => ("text/javascript", ""),
            ("/backend/auth/v1/.well-known/jwks.json", false) => (
                "application/json",
                r#"{"keys":[{"kty":"RSA","n":"n","e":"e"}]}"#,
            ),
            _ => panic!("unexpected request"),
        };
        Ok(Reply {
            status: 200,
            mime: mime.to_owned(),
            body: body.into(),
        })
    });
    assert!(
        result
            .iter()
            .all(|c| c.outcome == "ok" && c.status == Some(200))
    );
}

#[test]
fn failures_never_follow_redirects_or_emit_response_text() {
    for reason in ["network_error", "timeout"] {
        let result = probe(|path, head, _| {
            assert!(!head);
            if path == "/" {
                Ok(Reply {
                    status: 302,
                    mime: String::new(),
                    body: b"private".to_vec(),
                })
            } else {
                Err(reason)
            }
        });
        assert_eq!(result[0].status, Some(302));
        assert_eq!(result[1].outcome, "skipped");
        assert_eq!(result[2].outcome, reason);
        assert!(!serde_json::to_string(&result).unwrap().contains("private"));
    }
}

#[test]
fn invalid_alert_settings_never_contact_provider() {
    let client = Client::new();
    let url = "https://hooks.slack.com/services/T1/B1/FictionalToken123";
    for (webhook, id) in [
        (url, "0"),
        (url, "12\n"),
        ("https://example.invalid", "1"),
        (
            "https://hooks.slack.com//services/T1/B1/FictionalToken123",
            "1",
        ),
    ] {
        assert_eq!(
            alert::send(&client, webhook, id),
            "invalid_alert_configuration"
        );
    }
}

#[test]
fn alerts_use_only_the_fixed_notice_and_run_link() {
    let url = "https://hooks.slack.com/services/T1/B1/FictionalToken123";
    for (status, outcome) in [
        (Some(200), "provider_accepted"),
        (Some(302), "provider_rejected"),
        (None, "provider_unreachable"),
    ] {
        assert_eq!(
            alert::deliver(url, "123", |target, message| {
                assert_eq!(target.as_str(), url);
                assert!(
                    message["text"]
                        .as_str()
                        .unwrap()
                        .ends_with("/actions/runs/123")
                );
                assert!(!message.to_string().contains("FictionalToken123"));
                assert_eq!(message["unfurl_links"], false);
                assert_eq!(message["unfurl_media"], false);
                status
            }),
            outcome
        );
    }
}
