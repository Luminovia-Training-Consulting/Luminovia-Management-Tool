mod dao;
pub(crate) mod direct;
mod wire {
    //! Adapt the private calendar reader and compatibility fixtures to the shared renderer.
    //!
    //! This boundary ignores additive RPC fields, preserves the exact ordered facts for
    //! capability rechecks, and rejects malformed payloads before rendering private data.

    use jiff::Timestamp;
    use luminovia_backend::calendar_feed::{Event, EventKind, Snapshot as RenderSnapshot, render};
    #[cfg(test)]
    use serde::{
        Deserialize, Deserializer,
        de::{MapAccess, Visitor, value::MapAccessDeserializer},
    };
    #[cfg(test)]
    use std::fmt;

    pub(super) const MAX_ITEMS: usize = 2_000;
    const MAX_LABEL_UTF16: usize = 80;

    /// One validated event, including raw timestamp spellings used for exact equality.
    #[derive(Clone, PartialEq, Eq)]
    struct Item {
        id: String,
        kind: EventKind,
        title: String,
        starts_at: String,
        ends_at: String,
        starts_ns: i128,
        starts_ms: i64,
        ends_ms: i64,
        time_zone: String,
    }

    /// Ordered feed facts; equality intentionally includes every renderer input and raw date.
    #[derive(Clone, PartialEq, Eq)]
    pub(super) struct Snapshot {
        label: String,
        items: Vec<Item>,
    }

    #[cfg(test)]
    #[derive(Deserialize)]
    struct WireSnapshot {
        label: String,
        items: Vec<Object<WireItem>>,
    }

    #[cfg(test)]
    #[derive(Deserialize)]
    struct WireItem {
        id: String,
        kind: String,
        title: String,
        starts_at: String,
        ends_at: String,
        time_zone: String,
    }

    /// Require a JSON object while letting the wrapped struct stream map fields directly.
    /// Derived structs then reject duplicate known fields and skip unknown values without
    /// constructing an intermediate `serde_json::Value` tree.
    #[cfg(test)]
    struct Object<T>(T);

    #[cfg(test)]
    impl<'de, T> Deserialize<'de> for Object<T>
    where
        T: Deserialize<'de>,
    {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            struct ObjectVisitor<T>(std::marker::PhantomData<T>);

            impl<'de, T> Visitor<'de> for ObjectVisitor<T>
            where
                T: Deserialize<'de>,
            {
                type Value = Object<T>;

                fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                    formatter.write_str("a JSON object")
                }

                fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
                where
                    A: MapAccess<'de>,
                {
                    T::deserialize(MapAccessDeserializer::new(map)).map(Object)
                }
            }

            deserializer.deserialize_map(ObjectVisitor(std::marker::PhantomData))
        }
    }

    /// Parse a strict RFC 3339 instant (no annotations, omitted seconds, non-`±HH:MM` offsets, `>= 24h` offsets, or `:60`).
    fn parse_rfc3339(s: &str) -> Option<Timestamp> {
        let b = s.as_bytes();
        if b.len() < 20
            || !b[..4].iter().all(u8::is_ascii_digit)
            || b[4] != b'-'
            || !b[5..7].iter().all(u8::is_ascii_digit)
            || b[7] != b'-'
            || !b[8..10].iter().all(u8::is_ascii_digit)
            || !matches!(b[10], b'T' | b't' | b' ')
            || !b[11..13].iter().all(u8::is_ascii_digit)
            || b[13] != b':'
            || !b[14..16].iter().all(u8::is_ascii_digit)
            || b[16] != b':'
            || !b[17..19].iter().all(u8::is_ascii_digit)
            || b[17] >= b'6'
        {
            return None;
        }
        let mut i = 19;
        if b.get(i) == Some(&b'.') {
            i += 1;
            let frac_start = i;
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if i == frac_start {
                return None;
            }
        }
        let offset_ok = match &b[i..] {
            [b'Z' | b'z'] => true,
            [b'+' | b'-', h1, h2, b':', m1, m2] => {
                h1.is_ascii_digit()
                    && h2.is_ascii_digit()
                    && m1.is_ascii_digit()
                    && m2.is_ascii_digit()
                    && (*h1 - b'0') * 10 + (*h2 - b'0') < 24
                    && (*m1 - b'0') * 10 + (*m2 - b'0') < 60
            }
            _ => false,
        };
        if !offset_ok {
            return None;
        }
        s.parse::<Timestamp>().ok()
    }

    // Keep the full precision for ordering even though the renderer takes
    // milliseconds. A pre-epoch partial millisecond rounds towards the past.
    fn nanos(raw: &str) -> Option<i128> {
        Some(parse_rfc3339(raw)?.as_nanosecond())
    }
    fn millis(value: i128) -> Option<i64> {
        value.div_euclid(1_000_000).try_into().ok()
    }
    fn instant(raw: &str) -> Option<i64> {
        millis(nanos(raw)?)
    }

    pub(super) type FeedRow = (String, String, String, String, String, bool);

    // Direct reads pin DateStyle and UTC in the transaction. Reuse each owned
    // timestamp buffer instead of formatting and reparsing it via a second codec.
    pub(super) fn utc(mut raw: String) -> Option<String> {
        if raw.as_bytes().get(10) != Some(&b' ') || !raw.ends_with("+00") {
            return None;
        }
        raw.replace_range(10..11, "T");
        raw.truncate(raw.len() - 3);
        raw.push('Z');
        Some(raw)
    }

    fn snapshot(
        label: String,
        rows: impl ExactSizeIterator<Item = Option<FeedRow>>,
    ) -> Option<Snapshot> {
        if rows.len() > MAX_ITEMS
            || label.encode_utf16().take(MAX_LABEL_UTF16 + 1).count() > MAX_LABEL_UTF16
        {
            return None;
        }
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let (id, title, starts_at, ends_at, time_zone, personal) = row?;
            if !luminovia_backend::identifiers::is_uuid_lower(&id) {
                return None;
            }
            let starts_ns = nanos(&starts_at)?;
            let starts_ms = millis(starts_ns)?;
            let ends_ms = instant(&ends_at)?;
            if ends_ms <= starts_ms {
                return None;
            }
            let kind = if personal {
                EventKind::Private
            } else {
                EventKind::Assignment
            };
            items.push(Item {
                id,
                title,
                time_zone,
                starts_at,
                ends_at,
                starts_ns,
                starts_ms,
                ends_ms,
                kind,
            });
        }
        Some(Snapshot { label, items })
    }

    pub(super) fn from_rows(label: String, rows: Vec<FeedRow>) -> Option<Snapshot> {
        let mut feed = snapshot(
            label,
            rows.into_iter()
                .map(|(id, title, start, end, zone, personal)| {
                    Some((id, title, utc(start)?, utc(end)?, zone, personal))
                }),
        )?;
        feed.items.sort_unstable_by(|a, b| {
            a.starts_ns
                .cmp(&b.starts_ns)
                .then_with(|| a.id.cmp(&b.id))
                .then_with(|| (a.kind == EventKind::Private).cmp(&(b.kind == EventKind::Private)))
        });
        Some(feed)
    }

    /// Decode one JSON object. Serde rejects missing or wrongly typed required fields;
    /// unknown fields are ignored for additive RPC compatibility.
    #[cfg(test)]
    pub(super) fn decode(bytes: &[u8]) -> Option<Snapshot> {
        let wire: WireSnapshot = serde_json::from_slice::<Object<WireSnapshot>>(bytes)
            .ok()?
            .0;
        snapshot(
            wire.label,
            wire.items.into_iter().map(|Object(item)| {
                let personal = match item.kind.as_str() {
                    "assignment" => false,
                    "private" => true,
                    _ => return None,
                };
                Some((
                    item.id,
                    item.title,
                    item.starts_at,
                    item.ends_at,
                    item.time_zone,
                    personal,
                ))
            }),
        )
    }

    impl Snapshot {
        /// Render through the existing bounded implementation; invalid IDs, intervals,
        /// Unicode, or timestamps therefore fail closed at the same trusted boundary.
        pub(super) fn render(&self, stamp_ms: i64) -> Option<String> {
            let events: Vec<_> = self
                .items
                .iter()
                .map(|item| Event {
                    id: &item.id,
                    kind: item.kind,
                    title: &item.title,
                    starts_at: &item.starts_at,
                    ends_at: &item.ends_at,
                    starts_ms: item.starts_ms,
                    ends_ms: item.ends_ms,
                    time_zone: &item.time_zone,
                })
                .collect();
            render(
                RenderSnapshot {
                    label: &self.label,
                    items: &events,
                },
                stamp_ms,
            )
            .ok()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn pre_epoch_submillisecond_timestamp_floors_to_previous_millisecond() {
            assert_eq!(instant("1969-12-31T23:59:59.999999Z"), Some(-1));
        }

        const ITEM: &str = r#"{"id":"bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97","kind":"assignment","title":"Fictional course","starts_at":"2026-10-25T02:30:00+02:00","ends_at":"2026-10-25T02:30:00+01:00","time_zone":"Europe/Berlin"}"#;

        fn payload(label: &str, items: &[&str]) -> Vec<u8> {
            format!(
                "{{\"label\":{},\"items\":[{}]}}",
                serde_json::to_string(label).unwrap(),
                items.join(",")
            )
            .into_bytes()
        }

        #[test]
        fn decodes_offsets_and_retains_raw_timestamp_equality() {
            let first = decode(&payload("Calendar", &[ITEM])).unwrap();
            let shifted = ITEM.replace("2026-10-25T02:30:00+02:00", "2026-10-25T00:30:00Z");
            let second = decode(&payload("Calendar", &[&shifted])).unwrap();
            assert_eq!(first.items[0].starts_ms, second.items[0].starts_ms);
            assert!(first != second);
            assert_eq!(first.items[0].starts_at, "2026-10-25T02:30:00+02:00");
            let body = first.render(1_797_156_000_000).unwrap();
            assert!(body.contains("DTSTART:20261025T003000Z\r\n"));
            assert!(body.contains("DTEND:20261025T013000Z\r\n"));
        }

        #[test]
        fn rejects_invalid_json_shapes_types_kinds_and_dates() {
            for bytes in [
            &b"null"[..],
            b"not json",
            br#"["x",[]]"#,
            br#"{"label":"x","label":"y","items":[]}"#,
            br#"{"label":null,"items":[]}"#,
            br#"{"label":"x","items":{}}"#,
            br#"{"label":"x","items":[{"id":1}]}"#,
            br#"{"label":"x","items":[["x"]]}"#,
            br#"{"label":"x","items":[{"id":"x","kind":"other","title":"x","starts_at":"2026-01-01T00:00:00Z","ends_at":"2026-01-02T00:00:00Z","time_zone":"UTC"}]}"#,
        ] {
            assert!(decode(bytes).is_none());
        }
            assert!(decode(&payload("x", &[ITEM])).is_some());
            let duplicate_id = ITEM.replacen(
            "\"id\":\"bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97\"",
            "\"id\":\"bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97\",\"id\":\"bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97\"",
            1,
        );
            assert!(decode(&payload("x", &[&duplicate_id])).is_none());
            for invalid in [
                "2026-01-01",
                "not-a-date",
                "2026-01-01T00:00:00",
                "2016-12-31T23:59:60Z",
            ] {
                let bad = ITEM.replace("2026-10-25T02:30:00+02:00", invalid);
                assert!(decode(&payload("x", &[&bad])).is_none());
            }
            let mut additive_item = ITEM.trim_end_matches('}').to_owned();
            additive_item.push_str(r#", "new_field": true}"#);
            assert!(decode(&payload("x", &[&additive_item])).is_some());
        }

        #[test]
        fn equality_covers_all_facts_and_order() {
            let base = decode(&payload("x", &[ITEM])).unwrap();
            for (from, to) in [
                ("Fictional course", "Changed course"),
                ("assignment", "private"),
                ("Europe/Berlin", "UTC"),
                ("2026-10-25T02:30:00+01:00", "2026-10-25T03:30:00+01:00"),
            ] {
                let changed = ITEM.replace(from, to);
                assert!(base != decode(&payload("x", &[&changed])).unwrap());
            }
            assert!(base != decode(&payload("other", &[ITEM])).unwrap());
            let other = ITEM.replace("bb1f0c6e", "cc1f0c6e");
            assert!(
                decode(&payload("x", &[ITEM, &other])).unwrap()
                    != decode(&payload("x", &[&other, ITEM])).unwrap()
            );
            let mut extra = ITEM.trim_end_matches('}').to_owned();
            extra.push_str(r#", "ignored": {"nested": true}}"#);
            assert!(base == decode(&payload("x", &[&extra])).unwrap());
        }

        #[test]
        fn enforces_snapshot_and_renderer_limits() {
            assert!(decode(&payload(&"x".repeat(81), &[])).is_none());
            assert!(decode(&payload(&"😀".repeat(41), &[])).is_none());
            assert!(decode(&payload(&"😀".repeat(40), &[])).is_some());
            let too_many = format!(
                "{{\"label\":\"x\",\"items\":[{}]}}",
                vec![ITEM; MAX_ITEMS + 1].join(",")
            );
            assert!(decode(too_many.as_bytes()).is_none());

            let invalid_id = ITEM.replace("bb1f0c6e", "gb1f0c6e");
            assert!(decode(&payload("x", &[&invalid_id])).is_none());
            let misplaced_separator = ITEM.replace("bb1f0c6e-", "bb1f0c6-e");
            assert!(decode(&payload("x", &[&misplaced_separator])).is_none());
            let invalid_end =
                ITEM.replace("2026-10-25T02:30:00+01:00", "2026-10-25T02:30:00+02:00");
            assert!(decode(&payload("x", &[&invalid_end])).is_none());
            assert!(
                decode(&payload("x", &[ITEM]))
                    .unwrap()
                    .render(i64::MIN)
                    .is_none()
            );
        }
    }
}
#[derive(Clone)]
enum Source {
    #[cfg(test)]
    Fixture(std::sync::Arc<dyn Fn(&str) -> serde_json::Value + Send + Sync>),
    Storage(sqlx::PgPool),
}

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::any,
};
use sha2::{Digest, Sha256};
use tokio::time::{Instant, timeout_at};
use zeroize::Zeroizing;

const ROUTE: &str = "/functions/v1/calendar-feed";
const REQUEST_BUDGET: Duration = Duration::from_secs(10);

#[cfg(test)]
pub(crate) fn fixture(read: impl Fn(&str) -> serde_json::Value + Send + Sync + 'static) -> Router {
    router(Source::Fixture(std::sync::Arc::new(read)))
}
fn router(client: Source) -> Router {
    Router::new()
        .route(ROUTE, any(calendar_feed))
        .with_state(client)
}

async fn calendar_feed(State(client): State<Source>, request: Request) -> Response {
    if request.method() != axum::http::Method::GET {
        let mut headers = privacy_headers();
        headers.insert(header::ALLOW, HeaderValue::from_static("GET"));
        return response(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            headers,
        );
    }

    let Some(token) = parse_token(request.uri().query()) else {
        return unavailable();
    };
    // Discard the request URI and clear the decoded capability before any
    // database wait. Only the digest is needed for either authorization.
    drop(request);
    let hash = Zeroizing::new(token_hash(&Zeroizing::new(token)));
    let deadline = Instant::now() + REQUEST_BUDGET;

    // Both independent reads, decoding and synchronous rendering share one deadline.
    let Some(first) = snapshot_before(&client, &hash, deadline).await else {
        return unavailable();
    };
    if Instant::now() >= deadline {
        return unavailable();
    }
    let Some(stamp_ms) = now_millis() else {
        return unavailable();
    };
    let Some(body) = first.render(stamp_ms) else {
        return unavailable();
    };
    if Instant::now() >= deadline {
        return unavailable();
    }

    let Some(second) = snapshot_before(&client, &hash, deadline).await else {
        return unavailable();
    };
    if first != second || Instant::now() >= deadline {
        return unavailable();
    }

    let mut headers = privacy_headers();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline; filename=\"luminovia-calendar.ics\""),
    );
    response(StatusCode::OK, body, headers)
}

async fn snapshot_before(client: &Source, hash: &str, deadline: Instant) -> Option<wire::Snapshot> {
    if Instant::now() >= deadline {
        return None;
    }
    let result = timeout_at(deadline, async {
        match client {
            #[cfg(test)]
            Source::Fixture(read) => wire::decode(&serde_json::to_vec(&read(hash)).ok()?),
            Source::Storage(pool) => direct::snapshot(pool, hash).await,
        }
    })
    .await
    .ok()??;
    (Instant::now() < deadline).then_some(result)
}

fn parse_token(query: Option<&str>) -> Option<String> {
    let query = query?;
    let mut pairs = form_urlencoded::parse(query.as_bytes());
    let (key, value) = pairs.next()?;
    if key != "token" || pairs.next().is_some() {
        return None;
    }
    let token = value.into_owned();
    (token.len() == 64
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    .then_some(token)
}

fn token_hash(token: &str) -> String {
    luminovia_backend::hex::encode_lower(&Sha256::digest(token.as_bytes()))
}

fn now_millis() -> Option<i64> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(elapsed.as_millis()).ok()
}

fn unavailable() -> Response {
    response(
        StatusCode::NOT_FOUND,
        "calendar_unavailable",
        privacy_headers(),
    )
}

fn privacy_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, max-age=0"),
    );
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers
}

fn response(status: StatusCode, body: impl Into<Body>, headers: HeaderMap) -> Response {
    let mut response = Response::new(body.into());
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    if !response.headers().contains_key(header::CONTENT_TYPE) {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    async fn run_route(responses: Vec<serde_json::Value>) -> (StatusCode, String, Vec<String>) {
        let hashes = Arc::new(Mutex::new(Vec::new()));
        let observed = hashes.clone();
        let responses = Mutex::new(VecDeque::from(responses));
        let app = fixture(move |digest| {
            observed.lock().unwrap().push(digest.to_owned());
            responses.lock().unwrap().pop_front().unwrap_or_default()
        });
        let api_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api_address = api_listener.local_addr().unwrap();
        let api_server = tokio::spawn(async move {
            axum::serve(api_listener, app).await.unwrap();
        });

        let response = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{api_address}{ROUTE}?token={TOKEN}"))
            .send()
            .await
            .unwrap();
        let status = response.status();
        let body = response.text().await.unwrap();
        let hashes = hashes.lock().unwrap().clone();
        api_server.abort();
        let _ = api_server.await;
        (status, body, hashes)
    }

    fn snapshot(label: &str) -> serde_json::Value {
        serde_json::json!({
            "label": label,
            "items": [{
                "id": "bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97",
                "kind": "private",
                "title": "Fixture event",
                "starts_at": "2026-01-01T10:00:00Z",
                "ends_at": "2026-01-01T11:00:00Z",
                "time_zone": "UTC"
            }]
        })
    }

    fn expected_hash() -> String {
        token_hash(TOKEN)
    }

    #[test]
    fn query_requires_one_lowercase_hex_token_and_no_other_fields() {
        assert_eq!(
            parse_token(Some(&format!("token={TOKEN}"))),
            Some(TOKEN.to_owned())
        );
        assert_eq!(
            parse_token(Some(&format!("token={TOKEN}&token={TOKEN}"))),
            None
        );
        assert_eq!(parse_token(Some(&format!("token={TOKEN}&other=x"))), None);
        assert_eq!(parse_token(Some(&format!("Token={TOKEN}"))), None);
        assert_eq!(
            parse_token(Some(&format!("token={}", TOKEN.to_uppercase()))),
            None
        );
        assert_eq!(parse_token(Some("token=short")), None);
        assert_eq!(parse_token(Some("token=%ZZ")), None);
        assert_eq!(parse_token(None), None);
        assert_eq!(parse_token(Some("")), None);
    }

    #[test]
    fn token_hash_uses_sha256_lowercase_hex() {
        assert_eq!(
            token_hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[tokio::test]
    async fn method_and_invalid_query_fail_closed_with_privacy_headers() {
        let client = Source::Fixture(Arc::new(|_| panic!("unexpected calendar read")));
        let head = Request::builder()
            .method("HEAD")
            .uri(ROUTE)
            .body(Body::empty())
            .unwrap();
        let response = calendar_feed(State(client.clone()), head).await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(response.headers()[header::ALLOW], "GET");
        assert_privacy_headers(&response);

        let bad_query = Request::builder()
            .method("GET")
            .uri(format!("{ROUTE}?token={TOKEN}&token={TOKEN}"))
            .body(Body::empty())
            .unwrap();
        let response = calendar_feed(State(client), bad_query).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_privacy_headers(&response);
    }

    #[tokio::test]
    async fn registered_route_rejects_head_with_private_headers() {
        let client = Source::Fixture(Arc::new(|_| panic!("unexpected calendar read")));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, router(client)).await.unwrap();
        });

        let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
        socket
            .write_all(
                format!("HEAD {ROUTE} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut bytes = Vec::new();
        socket.read_to_end(&mut bytes).await.unwrap();
        server.abort();
        let _ = server.await;

        let response = String::from_utf8(bytes).unwrap();
        let (headers, _) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 405 "));
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("allow: GET"))
        );
        assert!(headers.lines().any(|line| {
            line.eq_ignore_ascii_case("cache-control: private, no-store, max-age=0")
        }));
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("pragma: no-cache"))
        );
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("x-content-type-options: nosniff"))
        );
        assert!(
            headers
                .lines()
                .any(|line| line.eq_ignore_ascii_case("referrer-policy: no-referrer"))
        );
    }

    #[tokio::test]
    async fn valid_route_fetches_twice_with_same_hash_and_returns_ics() {
        let (status, body, hashes) = run_route(vec![snapshot("Fixture calendar"); 2]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(body.contains("SUMMARY:Fixture event\r\n"));
        assert_eq!(hashes, vec![expected_hash(), expected_hash()]);
    }

    #[tokio::test]
    async fn changed_second_snapshot_fails_without_leaking_ics() {
        let (status, body, hashes) = run_route(vec![snapshot("Before"), snapshot("After")]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "calendar_unavailable");
        assert!(!body.contains("BEGIN:VCALENDAR"));
        assert_eq!(hashes, vec![expected_hash(), expected_hash()]);
    }

    #[tokio::test]
    async fn null_or_malformed_second_snapshot_fails_without_leaking_ics() {
        for invalid in [
            serde_json::Value::Null,
            serde_json::json!({"label": "broken"}),
        ] {
            let (status, body, hashes) = run_route(vec![snapshot("Stable"), invalid]).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body, "calendar_unavailable");
            assert!(!body.contains("BEGIN:VCALENDAR"));
            assert_eq!(hashes, vec![expected_hash(), expected_hash()]);
        }
    }

    #[tokio::test]
    async fn lost_assignment_is_not_disclosed_and_private_opt_in_survives() {
        let current = snapshot("Subscribed calendar");
        let mut initial = current.clone();
        let mut assignment = current["items"][0].clone();
        assignment["kind"] = "assignment".into();
        assignment["title"] = "Confidential assignment".into();
        assignment["id"] = "c07c53ca-88d7-4609-ac99-d8413c200667".into();
        initial["items"].as_array_mut().unwrap().push(assignment);
        let (status, body, hashes) = run_route(vec![initial, current.clone()]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "calendar_unavailable");
        assert_eq!(hashes, vec![expected_hash(); 2]);
        let mut fresh = current.clone();
        fresh["read_revision"] = 2.into();
        let (status, body, hashes) = run_route(vec![current, fresh]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(hashes, vec![expected_hash(); 2]);
        assert!(body.contains("SUMMARY:Fixture event"));
        assert!(!body.contains("Confidential assignment"));
        assert!(!body.contains(TOKEN));
    }

    #[tokio::test]
    async fn stable_event_id_does_not_authorize_stale_calendar_details() {
        let initial = snapshot("Stable");
        for (field, new_value) in [
            ("title", "New title"),
            ("ends_at", "2026-01-01T12:00:00Z"),
            ("time_zone", "Europe/Berlin"),
        ] {
            let mut changed = initial.clone();
            changed["items"][0][field] = new_value.into();
            let (status, body, hashes) = run_route(vec![initial.clone(), changed]).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body, "calendar_unavailable");
            assert_eq!(hashes, vec![expected_hash(); 2]);
        }
    }

    #[tokio::test]
    async fn unavailable_uses_private_headers() {
        let response = unavailable();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_privacy_headers(&response);
    }

    fn assert_privacy_headers(response: &Response) {
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store, max-age=0"
        );
        assert_eq!(response.headers()[header::PRAGMA], "no-cache");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/plain; charset=utf-8"
        );
    }
}
