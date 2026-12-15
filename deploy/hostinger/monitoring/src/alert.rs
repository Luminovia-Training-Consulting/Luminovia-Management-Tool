use reqwest::blocking::Client;
use serde_json::json;

const REPOSITORY: &str =
    "https://github.com/Luminovia-Training-Consulting/Luminovia-Management-Tool";

/// Send only the fixed uptime-failure notice. Return bounded status text and
/// never expose the webhook URL or provider response to the caller.
pub fn send(client: &Client, webhook: &str, run_id: &str) -> &'static str {
    deliver(webhook, run_id, |url, body| {
        client
            .post(url)
            .timeout(std::time::Duration::from_secs(6))
            .json(&body)
            .send()
            .ok()
            .map(|response| response.status().as_u16())
    })
}

pub(super) fn deliver(
    webhook: &str,
    run_id: &str,
    post: impl FnOnce(reqwest::Url, serde_json::Value) -> Option<u16>,
) -> &'static str {
    let Ok(url) = reqwest::Url::parse(webhook) else {
        return "invalid_alert_configuration";
    };
    let path: Vec<_> = url
        .path()
        .strip_prefix('/')
        .unwrap_or_default()
        .split('/')
        .collect();
    let valid_webhook = url.scheme() == "https"
        && url.host_str() == Some("hooks.slack.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.to_string() == webhook
        && path.len() == 4
        && path[0] == "services"
        && (2..=40).contains(&path[1].len())
        && path[1]
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && (2..=40).contains(&path[2].len())
        && path[2]
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && (8..=100).contains(&path[3].len())
        && path[3].bytes().all(|b| b.is_ascii_alphanumeric());
    let valid_run = (1..=30).contains(&run_id.len())
        && run_id.as_bytes()[0] != b'0'
        && run_id.bytes().all(|b| b.is_ascii_digit());
    if !valid_webhook || !valid_run {
        return "invalid_alert_configuration";
    }
    let body = json!({
        "text": format!("Luminovia development CMS uptime check failed. Review {REPOSITORY}/actions/runs/{run_id}"),
        "unfurl_links": false,
        "unfurl_media": false,
    });
    match post(url, body) {
        Some(200) => "provider_accepted",
        Some(_) => "provider_rejected",
        None => "provider_unreachable",
    }
}
