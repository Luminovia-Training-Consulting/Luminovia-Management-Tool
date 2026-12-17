use std::path::{Component, Path, PathBuf};

use super::Env;
use serde_json::Value;

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value, &'static str> {
    value
        .get(key)
        .ok_or("Self-hosted configuration is missing a required field.")
}
fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, &'static str> {
    field(value, key)?
        .as_str()
        .ok_or("Self-hosted configuration has an invalid field type.")
}
fn service<'a>(compose: &'a Value, name: &str) -> Result<&'a Value, &'static str> {
    field(field(compose, "services")?, name)
}
fn environment<'a>(compose: &'a Value, name: &str) -> Result<&'a Value, &'static str> {
    field(service(compose, name)?, "environment")
}
fn exact(value: Result<&str, &'static str>, expected: &str) -> Result<(), &'static str> {
    if value? == expected {
        Ok(())
    } else {
        Err("Self-hosted configuration failed a security policy check.")
    }
}
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}
fn required_env<'a>(env: &'a Value, name: &str) -> Result<&'a str, &'static str> {
    let value = text(env, name)?;
    if value.is_empty() {
        Err("Self-hosted runtime configuration is incomplete.")
    } else {
        Ok(value)
    }
}

pub(super) fn check(here: &Path, compose: &Value, server: &Env) -> Result<(), &'static str> {
    // The readiness probe must reach Envoy's bound private listener.
    if field(field(service(compose, "api-gw")?, "healthcheck")?, "test")?
        != &serde_json::json!(["CMD-SHELL", "timeout 1 bash -c '</dev/tcp/127.0.0.1/8000'"])
    {
        return Err("Gateway readiness probe is invalid.");
    }

    let auth = environment(compose, "auth")?;
    for (name, value) in [
        ("GOTRUE_LOG_LEVEL", "warn"),
        ("GOTRUE_DISABLE_SIGNUP", "true"),
        ("GOTRUE_PASSWORD_MIN_LENGTH", "8"),
        (
            "GOTRUE_PASSWORD_REQUIRED_CHARACTERS",
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ:abcdefghijklmnopqrstuvwxyz:0123456789:!@#$$%^&*()_+-=[]{}|;\\:,.<>?/",
        ),
        ("GOTRUE_EXTERNAL_ANONYMOUS_USERS_ENABLED", "false"),
        ("GOTRUE_EXTERNAL_PHONE_ENABLED", "false"),
        ("GOTRUE_MFA_TOTP_ENROLL_ENABLED", "false"),
        ("GOTRUE_MFA_TOTP_VERIFY_ENABLED", "false"),
        ("GOTRUE_MFA_PHONE_ENROLL_ENABLED", "false"),
        ("GOTRUE_MFA_PHONE_VERIFY_ENABLED", "false"),
        ("GOTRUE_MFA_WEB_AUTHN_ENROLL_ENABLED", "false"),
        ("GOTRUE_MFA_WEB_AUTHN_VERIFY_ENABLED", "false"),
        ("GOTRUE_MAILER_AUTOCONFIRM", "false"),
        ("GOTRUE_SMTP_HOST", "127.0.0.1"),
        ("GOTRUE_SMTP_PORT", "2525"),
    ] {
        exact(text(auth, name), value)?;
    }
    if Some(text(auth, "GOTRUE_SMTP_USER")?)
        != server.get("MAIL_RELAY_USERNAME").map(String::as_str)
        || Some(text(auth, "GOTRUE_SMTP_PASS")?)
            != server.get("MAIL_RELAY_PASSWORD").map(String::as_str)
    {
        return Err("SMTP settings do not match the generated server configuration.");
    }

    let workers = [
        "files",
        "invite-lecturer",
        "accounts",
        "course-documents",
        "learning-lti",
        "calendar-feed",
        "human-login",
        "company-integration",
        "portal-api",
        "website-enquiries",
        "mail-admin",
    ];
    let function_volumes = field(service(compose, "functions")?, "volumes")?
        .as_array()
        .ok_or("Function worker mounts are invalid.")?;
    let expected_root = normalize(&here.join("../../../supabase/functions"));
    for worker in std::iter::once("_shared").chain(workers.iter().copied()) {
        let target = format!("/home/deno/functions/{worker}");
        let mount = function_volumes
            .iter()
            .find(|volume| volume.get("target").and_then(Value::as_str) == Some(target.as_str()))
            .ok_or("Reviewed application worker mount is missing.")?;
        if text(mount, "type")? != "bind" || field(mount, "read_only")?.as_bool() != Some(true) {
            return Err("Reviewed application worker mount must be read-only.");
        }
        let source = Path::new(text(mount, "source")?);
        if normalize(source) != normalize(&expected_root.join(worker)) {
            return Err("Reviewed application worker source is invalid.");
        }
    }

    let functions = environment(compose, "functions")?;
    for name in [
        "SUPABASE_URL",
        "SUPABASE_ANON_KEY",
        "SUPABASE_SERVICE_ROLE_KEY",
        "PORTAL_APP_ORIGIN",
        "PORTAL_MAIL_RELAY_URL",
        "PORTAL_MAIL_RELAY_CONTROL_TOKEN",
        "PORTAL_ALLOWED_ORIGINS",
        "PORTAL_INVITES_ENABLED",
    ] {
        required_env(functions, name)?;
    }
    let router = std::fs::read_to_string(here.join("runtime/index.ts"))
        .map_err(|_| "Function router source is unavailable.")?;
    let declared = router
        .split_once("const PORTAL_FUNCTIONS = new Set([")
        .and_then(|(_, tail)| tail.split_once("]);"))
        .ok_or("Missing function router allowlist.")?
        .0;
    let active: Vec<String> =
        serde_json::from_str(&format!("[{}]", declared.trim().trim_end_matches(',')))
            .map_err(|_| "Malformed function router allowlist.")?;
    if active.len() != workers.len()
        || workers
            .iter()
            .any(|worker| !active.iter().any(|name| name == worker))
        || !router.contains(r#"const retiredRecovery = pathname === "/human-recovery";"#)
        || !router.contains("if (!retiredRecovery && !PORTAL_FUNCTIONS.has(service_name))")
    {
        return Err("Function router allowlist is invalid.");
    }

    if server
        .get("PORTAL_WEBSITE_ENQUIRIES_ENABLED")
        .map(String::as_str)
        != Some("false")
    {
        return Err("Website enquiry integration must be disabled.");
    }
    for (name, value) in [
        ("PORTAL_WEBSITE_ENQUIRIES_ENABLED", "false"),
        ("PORTAL_WEBSITE_INTEGRATION_TOKEN", ""),
        ("PORTAL_WEBSITE_ORIGIN", ""),
        ("PORTAL_WEBSITE_PRIVACY_NOTICE_VERSION", ""),
    ] {
        if text(functions, name).unwrap_or("<missing>") != value {
            return Err("Website enquiry integration settings are invalid.");
        }
    }
    exact(text(functions, "VERIFY_JWT"), "true")?;
    let functions_text = functions.to_string().to_ascii_lowercase();
    if functions_text.contains("scanner") || functions_text.contains("clamav") {
        return Err("Scanner services must not be exposed to application workers.");
    }
    exact(
        text(
            environment(compose, "storage")?,
            "ENABLE_IMAGE_TRANSFORMATION",
        ),
        "false",
    )?;
    Ok(())
}
