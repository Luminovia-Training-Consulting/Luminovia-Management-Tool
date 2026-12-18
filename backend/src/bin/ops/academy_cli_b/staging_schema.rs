//! Schema and public config validators for Academy staging plans.

use super::tools::is_lower_commit;
use super::{CliError, is_canonical_uuid, is_valid_edition};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "mode", deny_unknown_fields)]
pub enum SmtpConfig {
    #[serde(rename = "capture")]
    Capture {
        sender_email: String,
        sender_name: String,
    },
    #[serde(rename = "provider")]
    Provider {
        sender_email: String,
        sender_name: String,
        host: String,
        port: u16,
        security: String,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StagingConfig {
    pub version: u8,
    pub installation_id: String,
    pub edition: String,
    pub release_commit: String,
    pub portal_origin: String,
    pub api_base_url: String,
    pub compose_project: String,
    pub backend_network: String,
    pub data_directory: String,
    pub backup_directory: String,
    pub backup_retention_days: i64,
    pub data_region: String,
    pub time_zone: String,
    pub tls: String,
    pub smtp: SmtpConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PublicConfig {
    #[serde(rename = "VITE_SUPABASE_URL")]
    pub vite_supabase_url: String,
    #[serde(rename = "VITE_SUPABASE_PUBLISHABLE_KEY")]
    pub vite_supabase_publishable_key: String,
}

fn is_control_or_format(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00ad}'
                | '\u{061c}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
        )
}

fn is_project_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && (s.as_bytes()[0].is_ascii_lowercase() || s.as_bytes()[0].is_ascii_digit())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

fn is_data_region(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn is_private_directory(s: &str) -> bool {
    if s.len() > 240 || !s.starts_with('/') || s.ends_with('/') || s.contains("//") {
        return false;
    }
    let parts: Vec<&str> = s[1..].split('/').collect();
    parts.len() >= 2
        && parts.iter().all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
}

fn is_dns_name(host: &str) -> bool {
    if host.len() > 253
        || !host.contains('.')
        || host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return false;
    }
    host.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && (label.as_bytes()[0].is_ascii_lowercase() || label.as_bytes()[0].is_ascii_digit())
            && (label.as_bytes()[label.len() - 1].is_ascii_lowercase()
                || label.as_bytes()[label.len() - 1].is_ascii_digit())
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

fn is_sender_email(email: &str) -> bool {
    if email.len() > 254 {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._%+-".contains(&b))
    {
        return false;
    }
    let Some((host, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && (2..=63).contains(&tld.len())
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
}

fn is_sender_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 120
        && name.trim() == name
        && !name.chars().any(is_control_or_format)
}

fn is_valid_time_zone(zone: &str) -> bool {
    if zone.is_empty()
        || zone.len() > 80
        || !zone.as_bytes()[0].is_ascii_alphabetic()
        || !zone
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'/' | b'-'))
    {
        return false;
    }
    jiff::tz::TimeZone::get(zone).is_ok()
}

pub fn validate_staging_config(config: &StagingConfig) -> Result<(), CliError> {
    if config.version != 1
        || !is_canonical_uuid(&config.installation_id)
        || !is_valid_edition(&config.edition)
        || !is_lower_commit(&config.release_commit)
        || config.portal_origin.chars().count() > 300
        || config.api_base_url.chars().count() > 300
        || !is_project_name(&config.compose_project)
        || !is_project_name(&config.backend_network)
        || !is_private_directory(&config.data_directory)
        || !is_private_directory(&config.backup_directory)
        || config.backup_retention_days <= 0
        || !is_data_region(&config.data_region)
        || !is_valid_time_zone(&config.time_zone)
        || !matches!(config.tls.as_str(), "acme" | "operator-terminated")
    {
        return Err(CliError::new("academy_staging_config_invalid"));
    }
    match &config.smtp {
        SmtpConfig::Capture {
            sender_email,
            sender_name,
        } => {
            if !is_sender_email(sender_email) || !is_sender_name(sender_name) {
                return Err(CliError::new("academy_staging_config_invalid"));
            }
        }
        SmtpConfig::Provider {
            sender_email,
            sender_name,
            host,
            port,
            security,
        } => {
            let blocked_suffix = [
                ".localhost",
                ".local",
                ".internal",
                ".test",
                ".invalid",
                ".onion",
            ]
            .iter()
            .any(|sfx| host.ends_with(sfx));
            if !is_sender_email(sender_email)
                || !is_sender_name(sender_name)
                || !is_dns_name(host)
                || blocked_suffix
                || *port == 0
                || !matches!(security.as_str(), "implicit_tls" | "starttls")
            {
                return Err(CliError::new("academy_staging_config_invalid"));
            }
        }
    }
    Ok(())
}

pub fn validate_public_config_schema(pub_cfg: &PublicConfig) -> Result<(), CliError> {
    if pub_cfg.vite_supabase_url.chars().count() > 300
        || pub_cfg.vite_supabase_publishable_key.chars().count() > 2048
    {
        return Err(CliError::new("academy_staging_public_config_invalid"));
    }
    let key = &pub_cfg.vite_supabase_publishable_key;
    let is_sb = key.strip_prefix("sb_publishable_").is_some_and(|rest| {
        (16..=128).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    });
    let is_jwt = key.starts_with("eyJ") && {
        let mut parts = key.split('.');
        matches!(
            (parts.next(), parts.next(), parts.next(), parts.next()),
            (Some(h), Some(p), Some(s), None)
                if !h.is_empty()
                    && !p.is_empty()
                    && !s.is_empty()
                    && [h, p, s].iter().all(|part| {
                        part.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                    })
        )
    };
    if !is_sb && !is_jwt {
        return Err(CliError::new("academy_staging_public_config_invalid"));
    }
    Ok(())
}

/// Mirror `validatePublicConfig` from `vite-plugins/public-config.ts`.
pub fn validate_public_config(
    url: Option<&str>,
    key: Option<&str>,
    required: bool,
) -> Result<(), CliError> {
    let url = url.unwrap_or("");
    let key = key.unwrap_or("");
    if url.is_empty() && key.is_empty() && !required {
        return Ok(());
    }
    if url.is_empty() || key.is_empty() {
        return Err(CliError::new(
            "Both public Supabase environment variables are required for a release build.",
        ));
    }
    let endpoint = reqwest::Url::parse(url)
        .map_err(|_| CliError::new("Supabase URL must be an absolute HTTPS or loopback URL."))?;
    if !endpoint.username().is_empty() || endpoint.password().is_some() {
        return Err(CliError::new("Supabase URL must not contain credentials."));
    }
    let local = matches!(
        endpoint.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]")
    );
    if endpoint.scheme() != "https" && !(local && endpoint.scheme() == "http") {
        return Err(CliError::new(
            "Supabase must use HTTPS outside loopback development.",
        ));
    }
    if key.starts_with("sb_publishable_") {
        return Ok(());
    }
    if let Some(segment) = key.split('.').nth(1)
        && let Ok(decoded) = URL_SAFE_NO_PAD.decode(segment.as_bytes())
        && let Ok(data) = serde_json::from_slice::<Value>(&decoded)
        && data.get("role").and_then(Value::as_str) == Some("anon")
    {
        return Ok(());
    }
    Err(CliError::new(
        "Only a publishable or legacy anon Supabase key may be used by the browser. Server keys are forbidden.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_config_validation_rejects_secrets_and_insecure_urls() {
        assert!(validate_public_config(None, None, false).is_ok());
        assert!(validate_public_config(None, None, true).is_err());
        assert!(
            validate_public_config(
                Some("http://127.0.0.1:54321"),
                Some("sb_publishable_abc1234567890123"),
                true
            )
            .is_ok()
        );
        assert!(
            validate_public_config(
                Some("https://academy.example.invalid"),
                Some("sb_publishable_abc1234567890123"),
                true
            )
            .is_ok()
        );
        assert!(
            validate_public_config(
                Some("http://academy.example.invalid"),
                Some("sb_publishable_abc1234567890123"),
                true
            )
            .is_err()
        );
        assert!(
            validate_public_config(
                Some("https://user:pass@academy.example.invalid"),
                Some("sb_publishable_abc1234567890123"),
                true
            )
            .is_err()
        );
        assert!(
            validate_public_config(
                Some("https://academy.example.invalid"),
                Some("sb_secret_forbidden"),
                true
            )
            .is_err()
        );

        let anon_jwt = format!(
            "eyJhbGciOiJub25lIn0.{}.sig",
            URL_SAFE_NO_PAD.encode(br#"{"role":"anon"}"#)
        );
        assert!(
            validate_public_config(
                Some("https://academy.example.invalid"),
                Some(&anon_jwt),
                true
            )
            .is_ok()
        );
        let service_jwt = format!(
            "eyJhbGciOiJub25lIn0.{}.sig",
            URL_SAFE_NO_PAD.encode(br#"{"role":"service_role"}"#)
        );
        assert!(
            validate_public_config(
                Some("https://academy.example.invalid"),
                Some(&service_jwt),
                true
            )
            .is_err()
        );
    }

    #[test]
    fn staging_config_validation_checks_paths_dns_and_timezones() {
        let valid = StagingConfig {
            version: 1,
            installation_id: "c23c5015-398f-4d6a-9dd2-f7bb1d8b27ca".to_owned(),
            edition: "customer-managed".to_owned(),
            release_commit: "a".repeat(40),
            portal_origin: "https://academy.example.invalid".to_owned(),
            api_base_url: "https://academy.example.invalid/backend".to_owned(),
            compose_project: "academy_one".to_owned(),
            backend_network: "academy_net".to_owned(),
            data_directory: "/srv/academy/data".to_owned(),
            backup_directory: "/srv/academy/backups".to_owned(),
            backup_retention_days: 30,
            data_region: "eu-central".to_owned(),
            time_zone: "Asia/Kathmandu".to_owned(),
            tls: "acme".to_owned(),
            smtp: SmtpConfig::Provider {
                sender_email: "training@academy.example.com".to_owned(),
                sender_name: "Example Academy".to_owned(),
                host: "mail.example.com".to_owned(),
                port: 465,
                security: "implicit_tls".to_owned(),
            },
        };
        assert!(validate_staging_config(&valid).is_ok());

        let mut bad_tz = valid.clone();
        bad_tz.time_zone = "Fake/Zone".to_owned();
        assert!(validate_staging_config(&bad_tz).is_err());

        let mut bad_host = valid.clone();
        if let SmtpConfig::Provider { ref mut host, .. } = bad_host.smtp {
            *host = "mail.example.invalid".to_owned();
        }
        assert!(validate_staging_config(&bad_host).is_err());
    }
}
