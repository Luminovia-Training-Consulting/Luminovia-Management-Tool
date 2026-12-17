use reqwest::{RequestBuilder, Response, Url};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, time::Duration};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) struct Sample<T> {
    pub(super) duration_ms: f64,
    pub(super) error: Option<String>,
    pub(super) value: Option<T>,
    pub(super) bytes: usize,
}

fn sample<T>(
    started: tokio::time::Instant,
    error: Option<String>,
    value: Option<T>,
    bytes: usize,
) -> Sample<T> {
    Sample {
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        error,
        value,
        bytes,
    }
}

pub(super) async fn request<T, F, Fut>(
    base: &Url,
    request: RequestBuilder,
    bytes: usize,
    check: F,
) -> Sample<T>
where
    F: FnOnce(Response) -> Fut,
    Fut: Future<Output = Option<T>>,
{
    request_with_timeout(base, request, bytes, REQUEST_TIMEOUT, check).await
}

async fn request_with_timeout<T, F, Fut>(
    base: &Url,
    request: RequestBuilder,
    bytes: usize,
    timeout: Duration,
    check: F,
) -> Sample<T>
where
    F: FnOnce(Response) -> Fut,
    Fut: Future<Output = Option<T>>,
{
    let started = tokio::time::Instant::now();
    let deadline = started + timeout;
    if base.scheme() != "http"
        || base.host_str() != Some("127.0.0.1")
        || !base.username().is_empty()
        || base.password().is_some()
    {
        return sample(started, Some("transport".into()), None, bytes);
    }
    let (client, built) = request.build_split();
    let request = match built {
        Ok(request) => request,
        Err(_) => return sample(started, Some("transport".into()), None, bytes),
    };
    let target = request.url().clone();
    if target.origin() != base.origin()
        || target.scheme() != "http"
        || target.host_str() != Some("127.0.0.1")
        || !target.username().is_empty()
        || target.password().is_some()
    {
        return sample(started, Some("transport".into()), None, bytes);
    }
    let response = match tokio::time::timeout_at(deadline, client.execute(request)).await {
        Err(_) => return sample(started, Some("timeout".into()), None, bytes),
        Ok(Err(error)) => {
            return sample(
                started,
                Some(
                    if error.is_timeout() {
                        "timeout"
                    } else {
                        "transport"
                    }
                    .into(),
                ),
                None,
                bytes,
            );
        }
        Ok(Ok(response)) => response,
    };
    if response.url() != &target || response.status().is_redirection() {
        return sample(started, Some("transport".into()), None, bytes);
    }
    let status = response.status().as_u16();
    if status != 200 {
        return sample(started, Some(format!("http_{status}")), None, bytes);
    }
    match tokio::time::timeout_at(deadline, check(response)).await {
        Err(_) => sample(started, Some("timeout".into()), None, bytes),
        Ok(None) => sample(started, Some("response_check_failed".into()), None, bytes),
        Ok(Some(value)) => sample(started, None, Some(value), bytes),
    }
}

pub(super) async fn body(mut response: Response, max: usize) -> Option<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > max as u64)
    {
        return None;
    }
    let mut result = Vec::new();
    loop {
        let Some(chunk) = response.chunk().await.ok()? else {
            break;
        };
        if chunk.len() > max.saturating_sub(result.len()) {
            return None;
        }
        result.extend_from_slice(&chunk);
    }
    Some(result)
}

pub(super) fn summarize<T>(samples: &[Sample<T>]) -> Value {
    let mut failures = BTreeMap::<String, usize>::new();
    let mut latencies = Vec::new();
    let mut bytes = 0usize;
    for sample in samples {
        if let Some(error) = &sample.error {
            *failures.entry(error.clone()).or_default() += 1;
        } else {
            latencies.push(sample.duration_ms);
            bytes = bytes.saturating_add(sample.bytes);
        }
    }
    latencies.sort_by(f64::total_cmp);
    let percentile = |fraction: f64| -> Option<f64> {
        if latencies.is_empty() {
            return None;
        }
        let rank = (fraction * latencies.len() as f64).ceil() as usize;
        let value = latencies[rank.saturating_sub(1).min(latencies.len() - 1)];
        Some((value * 100.0).round() / 100.0)
    };
    json!({
        "requests": samples.len(), "succeeded": latencies.len(), "failures": failures,
        "p50Ms": percentile(0.50), "p95Ms": percentile(0.95), "p99Ms": percentile(0.99), "bytes": bytes
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::redirect::Policy;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[test]
    fn summary_uses_nearest_rank_for_successes_and_counts_failures() {
        let samples = [
            Sample {
                duration_ms: 2.0,
                error: None,
                value: None::<()>,
                bytes: 640,
            },
            Sample {
                duration_ms: 8.0,
                error: None,
                value: None::<()>,
                bytes: 640,
            },
            Sample {
                duration_ms: 100.0,
                error: Some("timeout".into()),
                value: None,
                bytes: 640,
            },
            Sample {
                duration_ms: 200.0,
                error: Some("http_503".into()),
                value: None,
                bytes: 640,
            },
        ];
        assert_eq!(
            summarize(&samples),
            json!({
                "requests": 4, "succeeded": 2, "failures": {"timeout": 1, "http_503": 1},
                "p50Ms": 2.0, "p95Ms": 8.0, "p99Ms": 8.0, "bytes": 1280
            })
        );
        assert_eq!(summarize::<()>(&[])["p95Ms"], Value::Null);
    }

    #[tokio::test]
    async fn local_http_samples_check_origin_status_redirect_and_body() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut request = [0u8; 1024];
                    let count = stream.read(&mut request).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&request[..count]);
                    if request.starts_with("GET /stall ") {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        return;
                    }
                    let (status, location) = if request.starts_with("GET /bad ") {
                        ("503 Service Unavailable", "")
                    } else if request.starts_with("GET /redirect ") {
                        ("302 Found", "Location: https://example.invalid/\r\n")
                    } else {
                        ("200 OK", "")
                    };
                    let body = b"local response body";
                    let headers = format!(
                        "HTTP/1.1 {status}\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(headers.as_bytes()).await;
                    let _ = stream.write_all(body).await;
                });
            }
        });
        let base = Url::parse(&format!("http://{address}/")).unwrap();
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .build()
            .unwrap();
        let read = |response| async move { body(response, 100).await };
        let success = request(&base, client.get(base.join("ok").unwrap()), 12, read).await;
        let status = request(&base, client.get(base.join("bad").unwrap()), 12, read).await;
        let stalled = request_with_timeout(
            &base,
            client.get(base.join("stall").unwrap()),
            12,
            Duration::from_millis(50),
            read,
        )
        .await;
        let redirect = request(&base, client.get(base.join("redirect").unwrap()), 12, read).await;
        let outside = request(
            &base,
            client.get(Url::parse("https://example.invalid/").unwrap()),
            12,
            read,
        )
        .await;
        assert_eq!(
            [
                success.error.as_deref(),
                status.error.as_deref(),
                stalled.error.as_deref(),
                redirect.error.as_deref(),
                outside.error.as_deref()
            ],
            [
                None,
                Some("http_503"),
                Some("timeout"),
                Some("transport"),
                Some("transport")
            ]
        );
        assert_eq!(
            success.value.as_deref(),
            Some(b"local response body".as_slice())
        );
    }
}
