use std::path::Path;

use serde_json::Value;

pub(super) fn auth(auth: &Value, enabled: bool, notices: bool) -> Result<(), &'static str> {
    let enabled = if enabled { "true" } else { "false" };
    let notices = if notices { "true" } else { "false" };
    let checks = [
        ("GOTRUE_MFA_TOTP_ENROLL_ENABLED", enabled),
        ("GOTRUE_MFA_TOTP_VERIFY_ENABLED", enabled),
        (
            "GOTRUE_MAILER_NOTIFICATIONS_MFA_FACTOR_ENROLLED_ENABLED",
            notices,
        ),
        (
            "GOTRUE_MAILER_NOTIFICATIONS_MFA_FACTOR_UNENROLLED_ENABLED",
            notices,
        ),
        (
            "GOTRUE_MAILER_TEMPLATES_MFA_FACTOR_ENROLLED_NOTIFICATION",
            "https://portal.example.invalid/mail-templates/authenticator-enrolled.html",
        ),
        (
            "GOTRUE_MAILER_TEMPLATES_MFA_FACTOR_UNENROLLED_NOTIFICATION",
            "https://portal.example.invalid/mail-templates/authenticator-unenrolled.html",
        ),
    ];
    for (key, expected) in checks {
        if auth.get(key).and_then(Value::as_str) != Some(expected) {
            return Err("authenticator environment settings do not match the requested mode");
        }
    }
    Ok(())
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok())
}

fn image_is_digest(image: &str) -> bool {
    let Some((name, digest)) = image.rsplit_once("@sha256:") else {
        return false;
    };
    !name.is_empty()
        && digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn exact_array(value: Option<&Value>, expected: &[&str]) -> bool {
    let Some(values) = value.and_then(Value::as_array) else {
        return false;
    };
    values.len() == expected.len()
        && values
            .iter()
            .zip(expected)
            .all(|(value, expected)| value.as_str() == Some(expected))
}

fn volume_source_exists(volume: &Value, data_directory: &Path) -> bool {
    if text(volume, "type") != Some("bind") {
        return true;
    }
    let Some(source) = text(volume, "source") else {
        return false;
    };
    let source = Path::new(source);
    source.starts_with(data_directory) || source.exists()
}

pub(super) fn services(compose: &Value, data_directory: &Path) -> Result<(), &'static str> {
    let services = compose
        .get("services")
        .and_then(Value::as_object)
        .ok_or("compose services are missing")?;
    let mut names: Vec<_> = services.keys().map(String::as_str).collect();
    names.sort_unstable();
    let expected = [
        "api-gw",
        "auth",
        "db",
        "functions",
        "mail-relay",
        "mailpit",
        "realtime",
        "rest",
        "storage",
    ];
    if names != expected {
        return Err("compose service set does not match the self-hosted stack");
    }

    for (name, service) in services {
        if !text(service, "image").is_some_and(image_is_digest) {
            return Err("a compose service image is not pinned by digest");
        }
        let healthcheck = service
            .get("healthcheck")
            .and_then(Value::as_object)
            .ok_or("a compose service healthcheck is missing")?;
        let expected_start = match name.as_str() {
            "mailpit" => "30s",
            "mail-relay" => "10s",
            _ => "1m0s",
        };
        if healthcheck.get("interval").and_then(Value::as_str) != Some("30s")
            || healthcheck.get("start_interval").and_then(Value::as_str) != Some("5s")
            || healthcheck.get("start_period").and_then(Value::as_str) != Some(expected_start)
            || healthcheck.get("timeout").and_then(Value::as_str) != Some("5s")
            || healthcheck.get("retries").and_then(Value::as_u64) != Some(3)
        {
            return Err("a compose service healthcheck does not match the required bounds");
        }

        let ports = service.get("ports").and_then(Value::as_array);
        if name == "mailpit" || name == "auth" {
            let ports = ports.ok_or("a loopback service port is missing")?;
            if ports.len() != 1
                || text(&ports[0], "host_ip") != Some("127.0.0.1")
                || ports[0].get("target").and_then(Value::as_u64)
                    != Some(if name == "mailpit" { 8025 } else { 2526 })
            {
                return Err("a published service port is not restricted to loopback");
            }
        } else if ports.is_some_and(|ports| !ports.is_empty()) {
            return Err("an unexpected host port is published");
        }

        if name == "mail-relay"
            && (text(service, "network_mode") != Some("service:auth")
                || text(service, "image")
                    != Some(
                        "python:3.13.18-alpine3.25@sha256:db8e2df4e2c2fda5756b27db844d5e68876ea07635c67f0a38b42db3a8c396b8",
                    )
                || service.get("read_only").and_then(Value::as_bool) != Some(true)
                || text(service, "user") != Some("10001:10001")
                || number(service.get("mem_limit").unwrap_or(&Value::Null))
                    != Some(96.0 * 1024.0 * 1024.0)
                || !exact_array(service.get("cap_drop"), &["ALL"]))
        {
            return Err("mail relay isolation settings do not match the required policy");
        }

        if let Some(volumes) = service.get("volumes") {
            let volumes = volumes
                .as_array()
                .ok_or("a compose volume list is malformed")?;
            for volume in volumes {
                if !volume_source_exists(volume, data_directory) {
                    return Err("a bind mount source is missing");
                }
            }
        }
    }
    Ok(())
}
