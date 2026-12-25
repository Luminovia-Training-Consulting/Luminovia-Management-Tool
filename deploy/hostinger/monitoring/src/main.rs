mod alert;
mod content;
#[cfg(test)]
mod contract;
mod report;

use report::Check;
use reqwest::{blocking::Client, header, redirect::Policy};
use std::{
    env,
    io::Read,
    process::ExitCode,
    time::{Duration, Instant},
};

fn approved(origin: &str) -> bool {
    let Ok(instance) =
        serde_json::from_str::<serde_json::Value>(include_str!("../../instance.json"))
    else {
        return false;
    };
    instance["environment"] == "development"
        && instance["portalOrigin"] == origin
        && reqwest::Url::parse(origin).is_ok_and(|url| {
            url.scheme() == "https" && url.origin().ascii_serialization() == origin
        })
}

struct Reply {
    status: u16,
    mime: String,
    body: Vec<u8>,
}
type Response = Result<Reply, &'static str>;

fn request(client: &Client, url: &str, head: bool, accept: &str) -> Response {
    let builder = if head {
        client.head(url)
    } else {
        client.get(url)
    };
    let res = builder
        .header(header::ACCEPT, accept)
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::ACCEPT_ENCODING, "identity")
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "timeout"
            } else {
                "network_error"
            }
        })?;
    let status = res.status().as_u16();
    let mime = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let mut body = Vec::new();
    if !head && status == 200 {
        res.take(65537).read_to_end(&mut body).map_err(|e| {
            if e.kind() == std::io::ErrorKind::TimedOut
                || e.kind() == std::io::ErrorKind::WouldBlock
                || e.get_ref()
                    .and_then(|err| err.downcast_ref::<reqwest::Error>())
                    .is_some_and(reqwest::Error::is_timeout)
            {
                "timeout"
            } else {
                "network_error"
            }
        })?;
    }
    Ok(Reply { status, mime, body })
}

fn check<T>(
    name: &'static str,
    get: impl FnOnce() -> Response,
    validate: impl FnOnce(&Reply) -> Option<T>,
) -> (Check, Option<T>) {
    let start = Instant::now();
    let response = get();
    let status = response.as_ref().ok().map(|r| r.status);
    let value = response
        .as_ref()
        .ok()
        .filter(|r| r.status == 200)
        .and_then(validate);
    let outcome = match response {
        Err(label) => label,
        Ok(r) if r.status != 200 => "unexpected_status",
        Ok(_) if value.is_none() => "unexpected_content",
        _ => "ok",
    };
    (
        Check {
            name,
            status,
            outcome,
            duration_ms: start.elapsed().as_millis() as u64,
        },
        value,
    )
}

fn probe(get: impl Fn(&str, bool, &str) -> Response + Sync) -> [Check; 3] {
    std::thread::scope(|scope| {
        let auth = scope.spawn(|| {
            check(
                "auth_jwks",
                || {
                    get(
                        "/backend/auth/v1/.well-known/jwks.json",
                        false,
                        "application/json, application/jwk-set+json",
                    )
                },
                |r| content::jwks(&r.mime, &r.body).then_some(()),
            )
            .0
        });
        let (shell, path) = check(
            "frontend",
            || get("/", false, "text/html"),
            |r| content::frontend(&r.mime, &r.body),
        );
        let module = match path {
            Some(path) => {
                check(
                    "frontend_module",
                    || get(&path, true, "*/*"),
                    |r| content::javascript(&r.mime).then_some(()),
                )
                .0
            }
            None => Check {
                name: "frontend_module",
                outcome: "skipped",
                status: None,
                duration_ms: 0,
            },
        };
        let auth_check = auth.join().unwrap_or(Check {
            name: "auth_jwks",
            outcome: "fail",
            status: None,
            duration_ms: 0,
        });
        [shell, module, auth_check]
    })
}

fn main() -> ExitCode {
    let origin = env::var("CMS_UPTIME_ORIGIN").unwrap_or_default();
    let valid = approved(&origin) && env::var("NODE_TLS_REJECT_UNAUTHORIZED").as_deref() != Ok("0");
    let Ok(client) = Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(8))
        .build()
    else {
        return ExitCode::FAILURE;
    };
    match env::args().nth(1).as_deref() {
        Some("alert") => {
            let outcome = if valid {
                alert::send(
                    &client,
                    &env::var("CMS_UPTIME_ALERT_WEBHOOK").unwrap_or_default(),
                    &env::var("GITHUB_RUN_ID").unwrap_or_default(),
                )
            } else {
                "invalid_alert_configuration"
            };
            println!("{outcome}");
            if outcome == "provider_accepted" {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("probe") => {
            let checks = valid.then(|| {
                probe(|path, head, accept| {
                    request(&client, &format!("{origin}{path}"), head, accept)
                })
            });
            let outcome = match &checks {
                None => "invalid_configuration",
                Some(rows) if rows.iter().all(|c| c.outcome == "ok") => "healthy",
                _ => "unhealthy",
            };
            if report::write(outcome, checks.as_ref().map_or(&[], |rows| rows.as_slice())).is_ok()
                && outcome == "healthy"
            {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        _ => ExitCode::FAILURE,
    }
}
