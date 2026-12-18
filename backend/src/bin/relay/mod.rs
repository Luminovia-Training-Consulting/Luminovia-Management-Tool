//! Private SMTP and control listeners. Credentials and leases are resolved by
//! the mail worker over authenticated IPC, never by a database service key.
mod control;
mod inbound;
mod ipc;
mod message;
mod network;
mod outbound;

use serde_json::{Value, json};
use std::{process::ExitCode, sync::Arc, time::Duration};
use subtle::ConstantTimeEq;
use tokio::{net::TcpListener, sync::Semaphore, time::timeout};

type Outcome<T> = Result<T, Failure>;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Failure {
    Connect,
    Tls,
    Authentication,
    Protocol,
    Timeout,
    Changed,
    Config,
    Uncertain,
    Rejected(u16),
    Scope,
}
impl Failure {
    fn code(self) -> &'static str {
        match self {
            Self::Connect => "connect_failed",
            Self::Tls => "tls_failed",
            Self::Authentication => "authentication_failed",
            Self::Timeout | Self::Uncertain => "timeout",
            Self::Changed => "configuration_changed",
            Self::Config => "configuration_unavailable",
            Self::Protocol | Self::Rejected(_) | Self::Scope => "protocol_failed",
        }
    }
}

struct Config {
    username: String,
    password: String,
    control_token: String,
    capture_auth_while_unconfigured: bool,
    academy_notifications: bool,
}
impl Config {
    fn load() -> Outcome<Self> {
        ipc::validate()?;
        let secret = |suffix: &str| {
            std::env::var(format!("PORTAL_MAIL_RELAY_{suffix}"))
                .ok()
                .filter(|s| !s.is_empty() && s.len() <= 8192 && !s.contains(['\r', '\n']))
                .ok_or(Failure::Config)
        };
        let username = secret("USERNAME")?;
        if !mailbox(&username) {
            return Err(Failure::Config);
        }
        Ok(Self {
            username,
            password: secret("PASSWORD")?,
            control_token: secret("CONTROL_TOKEN")?,
            capture_auth_while_unconfigured: std::env::var("PORTAL_MAIL_RELAY_CAPTURE_PENDING")
                .as_deref()
                == Ok("true"),
            academy_notifications: std::env::var("PORTAL_MAIL_RELAY_ACADEMY_NOTIFICATIONS")
                .as_deref()
                == Ok("true"),
        })
    }
}

fn equal(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}
fn uuid(s: &str) -> bool {
    luminovia_backend::identifiers::is_uuid_lower(s)
}
fn mailbox(s: &str) -> bool {
    s.len() <= 254
        && s.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
        && s.bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'<' | b'>'))
}
fn check_transport(settings: &Value, require_enabled: bool) -> Outcome<()> {
    let username = settings["username"].as_str().ok_or(Failure::Config)?;
    let password = settings["password"].as_str().ok_or(Failure::Config)?;
    if (require_enabled && settings["enabled"] != true)
        || !settings["host"].as_str().is_some_and(network::valid_host)
        || !settings["port"]
            .as_u64()
            .is_some_and(|p| (1..=65535).contains(&p))
        || !matches!(
            settings["security"].as_str(),
            Some("implicit_tls" | "starttls")
        )
        || username.is_empty()
        || username.len() > 254
        || !username.bytes().all(|c| (32..=126).contains(&c))
        || (settings["protocol"] == "imap" && !mailbox(username))
        || password.is_empty()
        || password.chars().count() > 1024
        || password.chars().any(char::is_control)
    {
        return Err(Failure::Config);
    }
    Ok(())
}

async fn submit(raw: &[u8], recipient: &str, settings: &Value, academy: bool) -> Outcome<()> {
    if raw.len() > 4 * 1024 * 1024 || !mailbox(recipient) {
        return Err(Failure::Protocol);
    }
    if !settings["sender_email"].as_str().is_some_and(mailbox) {
        return Err(Failure::Config);
    }
    let (bytes, ticket) = message::prepare(raw, settings, academy)?;
    let lease = ticket.as_ref().map(|(a, b)| (a.as_str(), b.as_str()));
    if academy != lease.is_some() {
        return Err(Failure::Scope);
    }
    outbound::smtp(settings, Some((recipient, &bytes, lease))).await
}
async fn deliver(config: &Config, raw: &[u8], recipient: &str, auth_listener: bool) -> Outcome<()> {
    let settings = ipc::call("get_mail_delivery_transport", json!({})).await?;
    if auth_listener && config.capture_auth_while_unconfigured && settings["enabled"] == false {
        return outbound::capture(raw, recipient).await;
    }
    check_transport(&settings, true)?;
    submit(
        raw,
        recipient,
        &settings,
        !auth_listener && config.academy_notifications,
    )
    .await
}

async fn probe(claim: &mut Value, recipient: Option<&str>) -> Outcome<()> {
    check_transport(claim, false)?;
    match (claim["protocol"].as_str(), recipient) {
        (Some("smtp"), Some(address)) if mailbox(address) => {
            claim["sender_name"] = json!("");
            submit(&message::probe(address), address, claim, false).await
        }
        (Some("smtp"), None) => outbound::smtp(claim, None).await,
        (Some("imap"), None) => network::imap(claim).await,
        _ => Err(Failure::Protocol),
    }
}
async fn connection_test(id: &str, recipient: Option<&str>) -> Value {
    let failed = |code: &str| json!({"status":"failed","error_code":code});
    let Ok(mut claim) = ipc::call("claim_mail_connection_test", json!({"p_test_id":id})).await
    else {
        return failed(Failure::Config.code());
    };
    if claim["status"] != "running" {
        let code = claim["error_code"].as_str().unwrap_or_default();
        return failed(
            [
                Failure::Connect,
                Failure::Tls,
                Failure::Authentication,
                Failure::Protocol,
                Failure::Timeout,
                Failure::Changed,
            ]
            .into_iter()
            .map(Failure::code)
            .find(|&v| v == code)
            .unwrap_or(Failure::Config.code()),
        );
    }
    let result = timeout(Duration::from_secs(60), probe(&mut claim, recipient))
        .await
        .unwrap_or(Err(Failure::Timeout));
    let saved=ipc::call("complete_mail_connection_test",json!({"p_test_id":id,"p_success":result.is_ok(),"p_error_code":result.err().map(Failure::code)})).await;
    match (saved, result) {
        (Err(_), _) => failed(Failure::Config.code()),
        (_, Err(e)) => failed(e.code()),
        (Ok(Value::Bool(true)), _) => json!({"status":"succeeded","error_code":null}),
        (Ok(Value::Bool(false)), _) => failed(Failure::Changed.code()),
        _ => failed(Failure::Config.code()),
    }
}
async fn listen(listener: TcpListener, config: Arc<Config>, auth: bool) -> std::io::Result<()> {
    let limit = Arc::new(Semaphore::new(2));
    loop {
        let (stream, _) = listener.accept().await?;
        let Ok(permit) = limit.clone().try_acquire_owned() else {
            continue;
        };
        let config = config.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = inbound::handle(&config, stream, auth).await;
        });
    }
}
async fn run(config: Arc<Config>) -> std::io::Result<()> {
    let auth = TcpListener::bind("127.0.0.1:2525").await?;
    let notices = TcpListener::bind("0.0.0.0:2526").await?;
    let http = TcpListener::bind("0.0.0.0:8080").await?;
    tokio::try_join!(
        listen(auth, config.clone(), true),
        listen(notices, config.clone(), false),
        async {
            axum::serve(
                http,
                control::router(config)
                    .into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await
        }
    )?;
    Ok(())
}
pub(super) async fn serve() -> ExitCode {
    let Ok(config) = Config::load() else {
        eprintln!("mail relay configuration unavailable");
        return ExitCode::FAILURE;
    };
    if run(Arc::new(config)).await.is_err() {
        eprintln!("mail relay unavailable");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
pub(super) async fn health() -> ExitCode {
    if let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()
        && let Ok(response) = client.get("http://127.0.0.1:8080/health").send().await
        && response.status() == reqwest::StatusCode::OK
    {
        return ExitCode::SUCCESS;
    }
    ExitCode::FAILURE
}
