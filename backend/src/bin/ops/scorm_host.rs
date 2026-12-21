//! Cookie-free SCORM 1.2 launcher host.
//!
//! Ported from `scorm-runtime/host.mjs`.

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    response::Response,
};
use luminovia_backend::hex::is_lower_hex;
use std::collections::HashMap;
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::Arc;
use tokio::net::TcpListener;
#[cfg(test)]
use tokio::sync::watch;

#[derive(Clone, Debug)]
pub struct ScormHostConfig {
    pub portal_origin: String,
    pub domain: String,
    pub local_host: Option<String>,
}

fn is_valid_domain(domain: &str) -> bool {
    let mut parts = domain.split('.').peekable();
    let mut count = 0usize;
    let mut last = "";
    for label in parts.by_ref() {
        count += 1;
        last = label;
        if label.is_empty()
            || label.len() > 63
            || !label
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || !label
                .as_bytes()
                .last()
                .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            || !label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return false;
        }
    }
    count >= 2 && (2..=63).contains(&last.len()) && last.bytes().all(|b| b.is_ascii_lowercase())
}

fn is_valid_https_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("https://") else {
        return false;
    };
    let (host, port_opt) = match rest.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
    {
        return false;
    }
    port_opt.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn is_loopback_host_port(value: &str) -> bool {
    value
        .strip_prefix("127.0.0.1:")
        .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn registrable_pair(host: &str) -> Option<(&str, &str)> {
    let mut iter = host.rsplit('.');
    let tld = iter.next()?;
    let sld = iter.next()?;
    Some((sld, tld))
}

impl ScormHostConfig {
    pub fn new(
        portal_origin: &str,
        domain: &str,
        local_host: Option<&str>,
    ) -> Result<Self, String> {
        let parsed = reqwest::Url::parse(portal_origin).map_err(|_| {
            "The SCORM launcher requires a separate approved runtime domain and portal origin."
                .to_owned()
        })?;
        let canonical_origin = parsed.origin().ascii_serialization();
        let local_ok = local_host.is_some_and(|lh| {
            is_loopback_host_port(lh)
                && portal_origin
                    .strip_prefix("http://")
                    .is_some_and(is_loopback_host_port)
                && parsed
                    .host_str()
                    .zip(parsed.port())
                    .map(|(h, p)| format!("{h}:{p}"))
                    .as_deref()
                    != Some(lh)
        });

        let portal_host = parsed.host_str().unwrap_or("");
        let same_site = registrable_pair(portal_host) == registrable_pair(domain)
            && registrable_pair(domain).is_some();

        if portal_origin != canonical_origin
            || (!local_ok
                && (local_host.is_some()
                    || !is_valid_https_origin(portal_origin)
                    || !is_valid_domain(domain)
                    || same_site))
        {
            return Err(
                "The SCORM launcher requires a separate approved runtime domain and portal origin."
                    .to_owned(),
            );
        }

        Ok(Self {
            portal_origin: portal_origin.to_owned(),
            domain: domain.to_owned(),
            local_host: local_host.map(str::to_owned),
        })
    }
}

struct ScormState {
    config: ScormHostConfig,
    html: String,
    modules: HashMap<&'static str, Vec<u8>>,
    headers: HeaderMap,
}

fn security_headers(content_policy: &str) -> Result<HeaderMap, String> {
    let server_csp = content_policy.replacen("worker-src 'none'", "worker-src 'self'", 1);
    let mut headers = HeaderMap::new();
    for (k, v) in [
        ("Cache-Control", "no-store"),
        ("Content-Security-Policy", server_csp.as_str()),
        (
            "Permissions-Policy",
            "camera=(), microphone=(), geolocation=(), clipboard-read=(), clipboard-write=(), payment=(), usb=()",
        ),
        ("Referrer-Policy", "no-referrer"),
        ("X-Content-Type-Options", "nosniff"),
    ] {
        let name = HeaderName::from_str(k).map_err(|e| e.to_string())?;
        let val = HeaderValue::from_str(v).map_err(|e| e.to_string())?;
        headers.insert(name, val);
    }
    Ok(headers)
}

pub fn build_scorm_router(config: ScormHostConfig, root: &Path) -> Result<Router, String> {
    let mut modules = HashMap::new();
    for (route, rel) in [
        ("/runner.mjs", "runner.mjs"),
        ("/api.mjs", "api.mjs"),
        ("/virtual-files.js", "virtual-files.js"),
    ] {
        let bytes = fs::read(root.join(rel))
            .map_err(|e| format!("failed to read {}: {e}", root.join(rel).display()))?;
        modules.insert(route, bytes);
    }

    let content_policy = [
        "default-src 'none'",
        "script-src 'self' 'unsafe-inline'",
        "style-src 'self' 'unsafe-inline'",
        "img-src 'self' data:",
        "font-src 'self'",
        "media-src 'self'",
        "frame-src 'self' about:",
        "connect-src 'none'",
        "worker-src 'none'",
        "object-src 'none'",
        "base-uri 'none'",
        "form-action 'none'",
        &format!("frame-ancestors 'self' {}", config.portal_origin),
        "sandbox allow-same-origin allow-scripts",
    ]
    .join("; ");

    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"portal-origin\" content=\"{}\"><meta name=\"content-policy\" content=\"{content_policy}\"><title>SCORM 1.2</title><style>body{{margin:0}} iframe{{width:100%;height:100vh;border:0;display:block}}</style></head><body><script type=\"module\" src=\"/runner.mjs\"></script></body></html>",
        config.portal_origin
    );
    let headers = security_headers(&content_policy)?;

    let state = Arc::new(ScormState {
        config,
        html,
        modules,
        headers,
    });
    Ok(Router::new().fallback(handle_scorm).with_state(state))
}

async fn handle_scorm(State(state): State<Arc<ScormState>>, req: Request) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let accepted = match &state.config.local_host {
        Some(local) => host == *local,
        None => {
            let suffix = format!(".{}", state.config.domain);
            host.strip_suffix(&suffix)
                .is_some_and(|prefix| is_lower_hex(prefix, 32))
        }
    };
    let has_cookie = req.headers().contains_key(header::COOKIE);
    let method_ok = matches!(*req.method(), Method::GET | Method::HEAD);
    let is_head = *req.method() == Method::HEAD;
    let target = req.uri().path();

    let body_opt: Option<(&[u8], &'static str)> = if target == "/launch" {
        Some((state.html.as_bytes(), "text/html; charset=utf-8"))
    } else {
        state
            .modules
            .get(target)
            .map(|b| (b.as_slice(), "text/javascript; charset=utf-8"))
    };

    let mut resp = Response::new(Body::empty());
    *resp.headers_mut() = state.headers.clone();

    if !accepted || has_cookie || !method_ok {
        *resp.status_mut() = StatusCode::NOT_FOUND;
        return resp;
    }
    let Some((bytes, mime)) = body_opt else {
        *resp.status_mut() = StatusCode::NOT_FOUND;
        return resp;
    };

    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    resp.headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from(bytes.len()));
    if !is_head {
        *resp.body_mut() = Body::from(bytes.to_vec());
    }
    resp
}

pub(super) fn resolve_scorm_root() -> PathBuf {
    if let Ok(explicit) = std::env::var("SCORM_RUNTIME_ROOT")
        && !explicit.is_empty()
    {
        return PathBuf::from(explicit);
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if cwd.join("runner.mjs").is_file() {
        cwd
    } else {
        cwd.join("deploy/lms-content/scorm")
    }
}

/// CLI entrypoint for `--scorm-host`.
pub async fn run_scorm_host(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --scorm-host");
        return ExitCode::SUCCESS;
    }
    let domain = std::env::var("SCORM_RUNTIME_DOMAIN").unwrap_or_default();
    let portal_origin = std::env::var("SCORM_PORTAL_ORIGIN").unwrap_or_default();
    let port: u16 = std::env::var("SCORM_RUNTIME_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5761);
    let config = match ScormHostConfig::new(&portal_origin, &domain, None) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let router = match build_scorm_router(config, &resolve_scorm_root()) {
        Ok(r) => r,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
        Ok(l) => l,
        Err(err) => {
            eprintln!("failed to bind SCORM host port {port}: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(err) = axum::serve(listener, router).await {
        eprintln!("SCORM host server error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_same_site_and_accepts_separate_domains() {
        assert!(
            ScormHostConfig::new(
                "https://portal.training.example",
                "scorm.training.example",
                None
            )
            .is_err()
        );
        assert!(
            ScormHostConfig::new(
                "https://portal.training.example",
                "scorm.runtime.example",
                None
            )
            .is_ok()
        );
        assert!(ScormHostConfig::new("http://127.0.0.1:5000", "", Some("127.0.0.1:5001")).is_ok());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn serves_launch_and_modules_and_rejects_cookies_or_wrong_hosts() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("runner.mjs"), "// runner").unwrap();
        fs::write(dir.path().join("api.mjs"), "// api").unwrap();
        fs::write(dir.path().join("virtual-files.js"), "// vf").unwrap();

        let cfg =
            ScormHostConfig::new("https://portal.example.net", "scorm.example.org", None).unwrap();
        let app = build_scorm_router(cfg, dir.path()).unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, mut rx) = watch::channel(false);
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = rx.changed().await;
                })
                .await;
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let valid_host = format!("{}.scorm.example.org", "a".repeat(32));
        let base = format!("http://{addr}");

        let ok_resp = client
            .get(format!("{base}/launch"))
            .header(header::HOST, &valid_host)
            .send()
            .await
            .unwrap();
        assert_eq!(ok_resp.status().as_u16(), 200);
        assert_eq!(ok_resp.headers()[header::CACHE_CONTROL], "no-store");

        let cookie_resp = client
            .get(format!("{base}/launch"))
            .header(header::HOST, &valid_host)
            .header(header::COOKIE, "a=b")
            .send()
            .await
            .unwrap();
        assert_eq!(cookie_resp.status().as_u16(), 404);

        let bad_host = client
            .get(format!("{base}/launch"))
            .header(header::HOST, "scorm.example.org")
            .send()
            .await
            .unwrap();
        assert_eq!(bad_host.status().as_u16(), 404);

        let _ = tx.send(true);
        let _ = server.await;
    }
}
