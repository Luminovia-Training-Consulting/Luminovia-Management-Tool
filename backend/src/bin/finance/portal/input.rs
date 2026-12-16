use axum::{
    body::{Bytes, HttpBody},
    extract::Request,
    http::{HeaderMap, StatusCode},
};
use http_body_util::{BodyExt, Limited};
use serde_json::Value;

const INPUT_LIMIT: usize = 1024 * 1024;
const QUERY_LIMIT: usize = 16 * 1024;

pub(super) async fn arguments(
    request: Request,
) -> Result<(Bytes, Value), (StatusCode, &'static str)> {
    const INVALID: (StatusCode, &str) = (StatusCode::BAD_REQUEST, "invalid_request");
    let query = request.uri().query().unwrap_or_default();
    let body = if request.method() == axum::http::Method::GET {
        if query.encode_utf16().take(QUERY_LIMIT).count() >= QUERY_LIMIT {
            return Err((StatusCode::URI_TOO_LONG, "request_uri_too_large"));
        }
        let mut pairs = form_urlencoded::parse(query.as_bytes());
        match pairs.next() {
            None => Bytes::from_static(b"{}"),
            Some((key, value)) if key == "input" && pairs.next().is_none() => {
                Bytes::from(value.into_owned())
            }
            _ => return Err(INVALID),
        }
    } else if !query.is_empty() {
        return Err(INVALID);
    } else if request.body().is_end_stream() {
        Bytes::from_static(b"{}")
    } else {
        let json = single_header(request.headers(), "content-type")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
        if !json {
            return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type"));
        }
        let bytes = Limited::new(request.into_body(), INPUT_LIMIT)
            .collect()
            .await
            .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"))?
            .to_bytes();
        // Match TextDecoder's handling of a single leading UTF-8 BOM.
        if bytes.starts_with(b"\xef\xbb\xbf") {
            bytes.slice(3..)
        } else {
            bytes
        }
    };
    // Forward the same validated bytes, including exact decimal digits.
    let parsed: Value = serde_json::from_slice(&body).map_err(|_| INVALID)?;
    if !parsed.is_object() {
        return Err(INVALID);
    }
    Ok((body, parsed))
}

fn single_header<'a>(
    headers: &'a HeaderMap,
    name: &'static str,
) -> Option<&'a axum::http::HeaderValue> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    values.next().is_none().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};

    #[tokio::test]
    async fn get_accepts_one_encoded_object_only() {
        for (uri, expected) in [
            ("/", "{}"),
            (
                "/?input=%7B%22label%22%3A%22K%C3%B6ln%22%7D",
                r#"{"label":"Köln"}"#,
            ),
        ] {
            let (raw, fields) = arguments(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(raw, expected);
            assert_eq!(fields, serde_json::from_str::<Value>(expected).unwrap());
        }
        for uri in [
            "/?input=",
            "/?key=%7B%7D",
            "/?input=%7B%7D&input=%7B%7D",
            "/?input=null",
            "/?input=[]",
        ] {
            let err = arguments(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap_err();
            assert_eq!(err.0, StatusCode::BAD_REQUEST);
        }
        let uri = format!("/?input=%7B%7D{}", "+".repeat(QUERY_LIMIT - 13));
        for (url, ok) in [(&uri, true), (&format!("{uri}+"), false)] {
            let result = arguments(Request::get(url.as_str()).body(Body::empty()).unwrap()).await;
            if ok {
                assert!(result.is_ok());
            } else {
                assert_eq!(result.unwrap_err().0, StatusCode::URI_TOO_LONG);
            }
        }
    }

    #[tokio::test]
    async fn writes_preserve_raw_numbers_and_enforce_transport_limits() {
        let raw = r#"{"amount":123456789123456789.123}"#;
        for method in ["POST", "PUT", "DELETE", "PATCH"] {
            let request = Request::builder()
                .method(method)
                .header("content-type", "Application/Json; charset=utf-8")
                .body(Body::from(format!("\u{feff}{raw}")))
                .unwrap();
            assert_eq!(arguments(request).await.unwrap().0, raw);
        }
        for len in [INPUT_LIMIT, INPUT_LIMIT + 1] {
            let request = Request::post("/")
                .header("content-type", "application/json")
                .body(Body::from(format!("{{}}{}", " ".repeat(len - 2))))
                .unwrap();
            let result = arguments(request).await;
            if len == INPUT_LIMIT {
                assert_eq!(result.unwrap().0.len(), len);
            } else {
                assert_eq!(result.unwrap_err().0, StatusCode::PAYLOAD_TOO_LARGE);
            }
        }
        for (uri, headers, body, status) in [
            ("/", 0, b"{}".as_slice(), 415),
            ("/", 2, b"{}", 415),
            ("/?input=%7B%7D", 1, b"{}", 400),
            ("/", 1, b"{", 400),
            ("/", 1, b"{\"key\":\"\xff\"}", 400),
            ("/", 1, b"[]", 400),
        ] {
            let mut request = Request::post(uri);
            for _ in 0..headers {
                request = request.header("content-type", "application/json");
            }
            assert_eq!(
                arguments(request.body(Body::from(body)).unwrap())
                    .await
                    .unwrap_err()
                    .0
                    .as_u16(),
                status
            );
        }
        assert_eq!(
            arguments(Request::delete("/").body(Body::empty()).unwrap())
                .await
                .unwrap()
                .0,
            "{}"
        );
    }
}
