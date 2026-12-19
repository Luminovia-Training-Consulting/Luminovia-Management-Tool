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
pub(super) fn check(compose: &Value, server: &Env) -> Result<(), &'static str> {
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

    let services = field(compose, "services")?
        .as_object()
        .ok_or("Self-hosted services map is invalid.")?;
    if services.get("functions").is_some() {
        return Err("Retired Edge functions service must not be present.");
    }
    for (name, definition) in services {
        let name_lower = name.to_ascii_lowercase();
        let def_lower = definition.to_string().to_ascii_lowercase();
        if name_lower.contains("scanner")
            || name_lower.contains("clamav")
            || def_lower.contains("scanner")
            || def_lower.contains("clamav")
        {
            return Err("Scanner services must not be present in self-hosted configuration.");
        }
    }
    if server
        .get("PORTAL_WEBSITE_ENQUIRIES_ENABLED")
        .map(String::as_str)
        != Some("false")
    {
        return Err("Website enquiry integration must be disabled.");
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
