use reqwest::header::HeaderMap;

const RESPONSE_LIMIT: usize = 8192;

pub(super) fn directive(headers: &HeaderMap, expected: &str) -> bool {
    headers
        .get_all(reqwest::header::CACHE_CONTROL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|value| value.trim().eq_ignore_ascii_case(expected))
}

pub(super) async fn bounded(mut response: reqwest::Response) -> Result<Vec<u8>, &'static str> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "transport")? {
        if body.len().saturating_add(chunk.len()) > RESPONSE_LIMIT {
            return Err("response_size");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
