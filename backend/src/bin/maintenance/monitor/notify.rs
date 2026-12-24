use serde_json::{Value, json};
use std::{net::SocketAddr, path::Path, time::Duration};
use tokio::{net::TcpStream, time::timeout};

#[path = "../../common/outbound.rs"]
mod outbound;

const MAX_MESSAGE: usize = 16 * 1024;
fn email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    value.len() <= 512
        && !local.is_empty()
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_+.%-".contains(&b))
        && luminovia_backend::mail_smtp_transport::valid_server_host(&domain.to_ascii_lowercase())
}

fn message(state: &Value, from: &str, to: &str) -> Option<Vec<u8>> {
    let incident = state.get("incident")?;
    let kind = incident.get("kind")?.as_str()?;
    let reason = match kind {
        "waiting_for_migration_review" => "migration review required",
        "operator_recovery_required" => "operator recovery required",
        "update_failed" => "update failed",
        "deployment_behind" => "release delayed",
        "installed_release_drift" => "installed release mismatch",
        "installation_unverified" => "installation unverified",
        "release_check_unavailable" => "release check unavailable",
        "frontend_unreachable" => "frontend unreachable",
        "auth_unreachable" => "authentication unreachable",
        "rest_unreachable" => "REST API unreachable",
        "health_unverified" => "health unverified",
        _ => return None,
    };
    let subject = format!("Luminovia CMS {reason}");
    let body = json!({
        "checkedAt": state.get("checkedAt")?,
        "status": kind,
        "installedCommit": state.get("installedCommit")?,
        "desiredCommit": state.get("desiredCommit")?,
        "lastFailedCommit": state.get("lastFailedCommit")?,
        "health": state.get("health")?,
    });
    let text = serde_json::to_string_pretty(&body)
        .ok()?
        .replace('\n', "\r\n");
    if text.len() > MAX_MESSAGE {
        return None;
    }
    Some(format!(
        "From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{text}\r\n"
    ).into_bytes())
}

async fn smtp(
    host: &str,
    username: &str,
    password: &str,
    recipient: &str,
    bytes: &[u8],
) -> Result<(), ()> {
    timeout(Duration::from_secs(30), async {
        let addresses: Vec<SocketAddr> =
            timeout(Duration::from_secs(8), tokio::net::lookup_host((host, 465)))
                .await
                .map_err(|_| ())?
                .map_err(|_| ())?
                .collect();
        if addresses.is_empty() || addresses.iter().any(|a| !outbound::public(a.ip())) {
            return Err(());
        }
        let mut last = None;
        for address in addresses {
            if let Ok(Ok(stream)) =
                timeout(Duration::from_secs(8), TcpStream::connect(address)).await
            {
                last = Some(stream);
                break;
            }
        }
        let stream = last.ok_or(())?;
        use rustls_platform_verifier::BuilderVerifierExt;
        let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|_| ())?
            .with_platform_verifier()
            .map_err(|_| ())?
            .with_no_client_auth();
        let server_name =
            rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(|_| ())?;
        let tls = timeout(
            Duration::from_secs(12),
            tokio_rustls::TlsConnector::from(std::sync::Arc::new(config))
                .connect(server_name, stream),
        )
        .await
        .map_err(|_| ())?
        .map_err(|_| ())?;
        use luminovia_backend::mail_smtp_transport::{Progress, Submission, deliver};
        let mut tls = tls;
        deliver(
            &mut tls,
            &mut Progress::default(),
            Submission {
                ehlo: "localhost",
                username,
                password,
                sender: username,
                recipient,
                message: bytes,
            },
        )
        .await
        .map(|_| ())
        .map_err(|_| ())
    })
    .await
    .map_err(|_| ())?
}

pub(super) async fn notify(directory: &Path, state: &Value) -> &'static str {
    let path = directory.join("smtp.json");
    if matches!(std::fs::symlink_metadata(&path),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
        return "journal_only";
    }
    let mut config = match super::files::read(&path, false) {
        Ok(value) => value,
        Err(_) => return "notification_failed",
    };
    let Some(map) = config.as_object() else {
        return "notification_configuration_invalid";
    };
    if map.len() != 4
        || !["host", "username", "password", "recipient"]
            .iter()
            .all(|key| map.contains_key(*key))
    {
        return "notification_configuration_invalid";
    }
    let Value::String(password) = config["password"].take() else {
        return "notification_configuration_invalid";
    };
    let password = zeroize::Zeroizing::new(password);
    let (Some(host), Some(username), Some(recipient)) = (
        config["host"].as_str(),
        config["username"].as_str(),
        config["recipient"].as_str(),
    ) else {
        return "notification_configuration_invalid";
    };
    if host.len() > 253
        || !luminovia_backend::mail_smtp_transport::valid_server_host(host)
        || !email(username)
        || !email(recipient)
        || password.is_empty()
        || password.len() > 512
        || password.bytes().any(|b| b.is_ascii_control())
    {
        return "notification_configuration_invalid";
    }
    let Some(bytes) = message(state, username, recipient) else {
        return "notification_configuration_invalid";
    };
    if bytes.len() > MAX_MESSAGE + 2048 {
        return "notification_configuration_invalid";
    }
    match smtp(host, username, &password, recipient, &bytes).await {
        Ok(()) => "sent",
        Err(()) => "notification_failed",
    }
}
