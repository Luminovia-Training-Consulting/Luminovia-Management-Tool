//! Native local handler for `/functions/v1/calendar-feed`.
//! Compiles under `--features finance-db` without requiring `calendar-api`.

use super::GatewayState;
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use hyper::body::Incoming;
use jiff::Timestamp;
use luminovia_backend::calendar_feed::{Event, EventKind, Snapshot as RenderSnapshot, render};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::{Instant, timeout_at};
use zeroize::Zeroizing;

const MAX_ITEMS: usize = 2_000;
const REQUEST_BUDGET: Duration = Duration::from_secs(10);

#[derive(Clone, PartialEq, Eq)]
struct FeedItem {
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

#[derive(Clone, PartialEq, Eq)]
struct FeedSnapshot {
    label: String,
    items: Vec<FeedItem>,
}

pub async fn handle(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    if request.method() != Method::GET {
        let mut headers = privacy_headers();
        headers.insert(header::ALLOW, HeaderValue::from_static("GET"));
        return text_response(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            headers,
        );
    }

    let Some(token) = parse_token(request.uri().query()) else {
        return unavailable();
    };
    drop(request);
    let hash = Zeroizing::new(luminovia_backend::hex::encode_lower(&Sha256::digest(
        token.as_bytes(),
    )));
    let deadline = Instant::now() + REQUEST_BUDGET;

    let Some(first) = read_snapshot(&state, &hash, deadline).await else {
        return unavailable();
    };
    let Some(stamp_ms) = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
    else {
        return unavailable();
    };
    let Some(body) = render_snapshot(&first, stamp_ms) else {
        return unavailable();
    };
    let Some(second) = read_snapshot(&state, &hash, deadline).await else {
        return unavailable();
    };
    if first != second {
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
    text_response(StatusCode::OK, body, headers)
}

async fn read_snapshot(
    state: &GatewayState,
    hash: &str,
    deadline: Instant,
) -> Option<FeedSnapshot> {
    timeout_at(deadline, async {
        let value = state
            .service_rpc_ok(
                "calendar_subscription_snapshot",
                &serde_json::json!({ "p_token_hash": hash }),
            )
            .await
            .ok()?;
        if value.is_null() {
            return None;
        }
        let label = value.get("label")?.as_str()?.to_owned();
        let rows = value.get("items")?.as_array()?;
        if rows.len() > MAX_ITEMS {
            return None;
        }
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let id = row.get("id")?.as_str()?.to_owned();
            let kind = match row.get("kind")?.as_str()? {
                "private" => EventKind::Private,
                "assignment" => EventKind::Assignment,
                _ => return None,
            };
            let title = row.get("title")?.as_str()?.to_owned();
            let starts_at = normalize_utc(row.get("starts_at")?.as_str()?.to_owned())?;
            let ends_at = normalize_utc(row.get("ends_at")?.as_str()?.to_owned())?;
            let time_zone = row.get("time_zone")?.as_str()?.to_owned();
            let starts_ns = parse_nanos(&starts_at)?;
            let ends_ns = parse_nanos(&ends_at)?;
            let starts_ms = starts_ns.div_euclid(1_000_000).try_into().ok()?;
            let ends_ms = ends_ns.div_euclid(1_000_000).try_into().ok()?;
            items.push(FeedItem {
                id,
                kind,
                title,
                starts_at,
                ends_at,
                starts_ns,
                starts_ms,
                ends_ms,
                time_zone,
            });
        }
        items.sort_by(|a, b| a.starts_ns.cmp(&b.starts_ns).then_with(|| a.id.cmp(&b.id)));
        Some(FeedSnapshot { label, items })
    })
    .await
    .ok()
    .flatten()
}

fn render_snapshot(snapshot: &FeedSnapshot, stamp_ms: i64) -> Option<String> {
    let events: Vec<Event<'_>> = snapshot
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
            label: &snapshot.label,
            items: &events,
        },
        stamp_ms,
    )
    .ok()
}

fn normalize_utc(mut raw: String) -> Option<String> {
    if raw.len() >= 22 && raw.as_bytes()[10] == b' ' {
        raw.replace_range(10..11, "T");
    }
    if let Some(prefix) = raw.strip_suffix("+00") {
        let mut out = prefix.to_owned();
        out.push('Z');
        return Some(out);
    }
    if let Some(prefix) = raw.strip_suffix("+00:00") {
        let mut out = prefix.to_owned();
        out.push('Z');
        return Some(out);
    }
    Some(raw)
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

fn parse_nanos(raw: &str) -> Option<i128> {
    Some(parse_rfc3339(raw)?.as_nanosecond())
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
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(token)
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

fn unavailable() -> Response<Body> {
    text_response(
        StatusCode::NOT_FOUND,
        "calendar_unavailable",
        privacy_headers(),
    )
}

fn text_response(status: StatusCode, body: impl Into<Body>, headers: HeaderMap) -> Response<Body> {
    let mut resp = Response::new(body.into());
    *resp.status_mut() = status;
    *resp.headers_mut() = headers;
    if !resp.headers().contains_key(header::CONTENT_TYPE) {
        resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
    }
    resp
}
