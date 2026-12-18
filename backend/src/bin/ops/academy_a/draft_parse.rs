//! Strict draft parser matching `academyCustomerDraftSchema`.

use super::AcademyError;
use super::common::RESERVED_ROOTS;
use super::draft_schema::{
    AcademyCustomerDraft, DraftBranding, DraftLicence, DraftPreferences, DraftSupport, DraftTarget,
    InitialAdministrator, LicenceLimits, academy_paths_overlap, is_uuid_v4_lower,
    is_valid_brand_text, is_valid_domain_labels, is_valid_email, is_valid_private_label,
    is_valid_reference, is_valid_release_commit, is_valid_runtime_directory, is_valid_time_zone,
};
use serde_json::{Map, Value};

fn normalize_origin(raw: &str) -> Option<(String, String)> {
    if raw.len() > 261 {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://")?;
    let host = rest.strip_suffix('/').unwrap_or(rest);
    if host.is_empty() || !is_valid_domain_labels(host) {
        return None;
    }
    Some((format!("https://{host}"), host.to_owned()))
}

fn check_allowed_keys(
    obj: &Map<String, Value>,
    allowed: &[&str],
    prefix: &str,
    issues: &mut Vec<String>,
) {
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            issues.push(if prefix.is_empty() {
                k.clone()
            } else {
                format!("{prefix}.{k}")
            });
        }
    }
}

fn parse_branding(obj: &Map<String, Value>, issues: &mut Vec<String>) -> DraftBranding {
    let Some(b) = obj.get("branding").and_then(Value::as_object) else {
        issues.push("branding".to_owned());
        return DraftBranding {
            name: String::new(),
            short_name: String::new(),
            theme: String::new(),
            theme_color: String::new(),
            approved_assets_reference: String::new(),
        };
    };
    check_allowed_keys(
        b,
        &[
            "name",
            "short_name",
            "theme",
            "theme_color",
            "approved_assets_reference",
        ],
        "branding",
        issues,
    );
    let name = b
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| is_valid_brand_text(s, 72))
        .unwrap_or_else(|| {
            issues.push("branding.name".to_owned());
            ""
        })
        .to_owned();
    let short_name = b
        .get("short_name")
        .and_then(Value::as_str)
        .filter(|s| is_valid_brand_text(s, 20))
        .unwrap_or_else(|| {
            issues.push("branding.short_name".to_owned());
            ""
        })
        .to_owned();
    let theme = b
        .get("theme")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "light" | "dark" | "system"))
        .unwrap_or_else(|| {
            issues.push("branding.theme".to_owned());
            ""
        })
        .to_owned();
    let theme_color = b
        .get("theme_color")
        .and_then(Value::as_str)
        .filter(|c| {
            c.strip_prefix('#')
                .is_some_and(|h| h.len() == 6 && h.bytes().all(|x| x.is_ascii_hexdigit()))
        })
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| {
            issues.push("branding.theme_color".to_owned());
            String::new()
        });
    let approved_assets_reference = b
        .get("approved_assets_reference")
        .and_then(Value::as_str)
        .filter(|s| is_valid_reference(s))
        .unwrap_or_else(|| {
            issues.push("branding.approved_assets_reference".to_owned());
            ""
        })
        .to_owned();
    DraftBranding {
        name,
        short_name,
        theme,
        theme_color,
        approved_assets_reference,
    }
}

fn parse_target(obj: &Map<String, Value>, purpose: &str, issues: &mut Vec<String>) -> DraftTarget {
    let Some(t) = obj.get("target").and_then(Value::as_object) else {
        issues.push("target".to_owned());
        return DraftTarget {
            edition: String::new(),
            portal_origin: String::new(),
            domain_status: String::new(),
            runtime_directory: String::new(),
            host_reference: String::new(),
            data_region: String::new(),
            tls: String::new(),
        };
    };
    check_allowed_keys(
        t,
        &[
            "edition",
            "portal_origin",
            "domain_status",
            "runtime_directory",
            "host_reference",
            "data_region",
            "tls",
        ],
        "target",
        issues,
    );
    let edition = t
        .get("edition")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "customer-self-hosted" | "customer-managed"))
        .unwrap_or_else(|| {
            issues.push("target.edition".to_owned());
            ""
        })
        .to_owned();
    let (portal_origin, host) = t
        .get("portal_origin")
        .and_then(Value::as_str)
        .and_then(normalize_origin)
        .unwrap_or_else(|| {
            issues.push("target.portal_origin".to_owned());
            (String::new(), String::new())
        });
    if !host.is_empty() {
        let vendor = host == "luminovia.org" || host.ends_with(".luminovia.org");
        let local_tld = [
            "localhost",
            "local",
            "internal",
            "test",
            "invalid",
            "example",
            "onion",
        ]
        .iter()
        .any(|tld| host == *tld || host.ends_with(&format!(".{tld}")));
        let fixture_dom = ["example.com", "example.org", "example.net"]
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")));
        if vendor || (purpose == "customer" && (local_tld || fixture_dom)) {
            issues.push("target.portal_origin".to_owned());
        }
    }
    let domain_status = t
        .get("domain_status")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "verified-by-operator" | "temporary-pending"))
        .unwrap_or_else(|| {
            issues.push("target.domain_status".to_owned());
            ""
        })
        .to_owned();
    let runtime_directory = t
        .get("runtime_directory")
        .and_then(Value::as_str)
        .filter(|s| is_valid_runtime_directory(s))
        .unwrap_or_else(|| {
            issues.push("target.runtime_directory".to_owned());
            ""
        })
        .to_owned();
    if !runtime_directory.is_empty()
        && RESERVED_ROOTS
            .iter()
            .any(|r| academy_paths_overlap(&runtime_directory, r))
    {
        issues.push("target.runtime_directory".to_owned());
    }
    let host_reference = t
        .get("host_reference")
        .and_then(Value::as_str)
        .filter(|s| is_valid_reference(s))
        .unwrap_or_else(|| {
            issues.push("target.host_reference".to_owned());
            ""
        })
        .to_owned();
    let data_region = t
        .get("data_region")
        .and_then(Value::as_str)
        .filter(|s| {
            (1..=63).contains(&s.len())
                && s.as_bytes()[0].is_ascii_alphanumeric()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        .unwrap_or_else(|| {
            issues.push("target.data_region".to_owned());
            ""
        })
        .to_owned();
    let tls = t
        .get("tls")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "acme" | "operator-terminated"))
        .unwrap_or_else(|| {
            issues.push("target.tls".to_owned());
            ""
        })
        .to_owned();
    DraftTarget {
        edition,
        portal_origin,
        domain_status,
        runtime_directory,
        host_reference,
        data_region,
        tls,
    }
}

fn parse_licence(obj: &Map<String, Value>, issues: &mut Vec<String>) -> DraftLicence {
    let Some(l) = obj.get("licence").and_then(Value::as_object) else {
        issues.push("licence".to_owned());
        return DraftLicence {
            release_commit: String::new(),
            limits: LicenceLimits {
                seat_count: 0,
                storage_bytes: 0,
                api_requests_per_minute: 0,
            },
            lms_package: None,
        };
    };
    check_allowed_keys(
        l,
        &["release_commit", "limits", "lms_package"],
        "licence",
        issues,
    );
    let release_commit = l
        .get("release_commit")
        .and_then(Value::as_str)
        .filter(|s| is_valid_release_commit(s))
        .unwrap_or_else(|| {
            issues.push("licence.release_commit".to_owned());
            ""
        })
        .to_owned();
    let limits = if let Some(lim) = l.get("limits").and_then(Value::as_object) {
        check_allowed_keys(
            lim,
            &["seat_count", "storage_bytes", "api_requests_per_minute"],
            "licence.limits",
            issues,
        );
        let seat_count = lim
            .get("seat_count")
            .and_then(Value::as_u64)
            .filter(|&v| v >= 1)
            .unwrap_or_else(|| {
                issues.push("licence.limits.seat_count".to_owned());
                0
            });
        let storage_bytes = lim
            .get("storage_bytes")
            .and_then(Value::as_u64)
            .filter(|&v| v >= 1)
            .unwrap_or_else(|| {
                issues.push("licence.limits.storage_bytes".to_owned());
                0
            });
        let api_requests_per_minute = lim
            .get("api_requests_per_minute")
            .and_then(Value::as_u64)
            .filter(|&v| (1..=u64::from(u32::MAX)).contains(&v))
            .unwrap_or_else(|| {
                issues.push("licence.limits.api_requests_per_minute".to_owned());
                0
            });
        LicenceLimits {
            seat_count,
            storage_bytes,
            api_requests_per_minute,
        }
    } else {
        issues.push("licence.limits".to_owned());
        LicenceLimits {
            seat_count: 0,
            storage_bytes: 0,
            api_requests_per_minute: 0,
        }
    };
    let lms_package = match l.get("lms_package") {
        None => None,
        Some(Value::String(s)) if matches!(s.as_str(), "standard" | "premium") => Some(s.clone()),
        _ => {
            issues.push("licence.lms_package".to_owned());
            None
        }
    };
    DraftLicence {
        release_commit,
        limits,
        lms_package,
    }
}

/// Strictly parse and normalize an Academy customer draft matching `academyCustomerDraftSchema`.
pub fn parse_draft(input: &Value) -> Result<AcademyCustomerDraft, AcademyError> {
    let mut issues: Vec<String> = Vec::new();
    let Some(obj) = input.as_object() else {
        return Err(AcademyError::new(
            "academy_draft_invalid",
            "Invalid draft fields: draft",
        ));
    };
    const TOP_KEYS: &[&str] = &[
        "version",
        "request_id",
        "purpose",
        "legal_customer_name",
        "branding",
        "initial_administrator",
        "target",
        "preferences",
        "smtp_mode",
        "backup_retention_days",
        "support",
        "licence",
    ];
    check_allowed_keys(obj, TOP_KEYS, "", &mut issues);

    if obj.get("version").and_then(Value::as_u64) != Some(1) {
        issues.push("version".to_owned());
    }
    let request_id = obj
        .get("request_id")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
        .filter(|s| is_uuid_v4_lower(s))
        .unwrap_or_else(|| {
            issues.push("request_id".to_owned());
            String::new()
        });
    let purpose = obj
        .get("purpose")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "customer" | "rehearsal"))
        .unwrap_or_else(|| {
            issues.push("purpose".to_owned());
            ""
        })
        .to_owned();
    let legal_customer_name = obj
        .get("legal_customer_name")
        .and_then(Value::as_str)
        .and_then(|s| is_valid_private_label(s, 120))
        .unwrap_or_else(|| {
            issues.push("legal_customer_name".to_owned());
            String::new()
        });
    let branding = parse_branding(obj, &mut issues);

    let initial_administrator =
        if let Some(a) = obj.get("initial_administrator").and_then(Value::as_object) {
            check_allowed_keys(
                a,
                &["email", "username"],
                "initial_administrator",
                &mut issues,
            );
            let email = a
                .get("email")
                .and_then(Value::as_str)
                .and_then(is_valid_email)
                .unwrap_or_else(|| {
                    issues.push("initial_administrator.email".to_owned());
                    String::new()
                });
            let username = match a.get("username") {
                None | Some(Value::Null) => None,
                Some(Value::String(u))
                    if (3..=32).contains(&u.len())
                        && u.as_bytes()[0].is_ascii_lowercase()
                        && u.as_bytes()[u.len() - 1].is_ascii_alphanumeric()
                        && !u.as_bytes()[u.len() - 1].is_ascii_uppercase()
                        && u.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b)
                        }) =>
                {
                    Some(u.clone())
                }
                _ => {
                    issues.push("initial_administrator.username".to_owned());
                    None
                }
            };
            InitialAdministrator { email, username }
        } else {
            issues.push("initial_administrator".to_owned());
            InitialAdministrator {
                email: String::new(),
                username: None,
            }
        };

    let target = parse_target(obj, &purpose, &mut issues);

    let preferences = if let Some(p) = obj.get("preferences").and_then(Value::as_object) {
        check_allowed_keys(p, &["locale", "time_zone"], "preferences", &mut issues);
        let locale = p
            .get("locale")
            .and_then(Value::as_str)
            .filter(|s| matches!(*s, "de" | "en"))
            .unwrap_or_else(|| {
                issues.push("preferences.locale".to_owned());
                ""
            })
            .to_owned();
        let time_zone = p
            .get("time_zone")
            .and_then(Value::as_str)
            .filter(|s| is_valid_time_zone(s))
            .unwrap_or_else(|| {
                issues.push("preferences.time_zone".to_owned());
                ""
            })
            .to_owned();
        DraftPreferences { locale, time_zone }
    } else {
        issues.push("preferences".to_owned());
        DraftPreferences {
            locale: String::new(),
            time_zone: String::new(),
        }
    };

    let smtp_mode = obj
        .get("smtp_mode")
        .and_then(Value::as_str)
        .filter(|s| matches!(*s, "capture" | "provider"))
        .unwrap_or_else(|| {
            issues.push("smtp_mode".to_owned());
            ""
        })
        .to_owned();
    let backup_retention_days = obj
        .get("backup_retention_days")
        .and_then(Value::as_u64)
        .filter(|&d| d >= 1)
        .unwrap_or_else(|| {
            issues.push("backup_retention_days".to_owned());
            0
        });

    let support = if let Some(s) = obj.get("support").and_then(Value::as_object) {
        check_allowed_keys(
            s,
            &["agreement_reference", "contact_email"],
            "support",
            &mut issues,
        );
        let agreement_reference = s
            .get("agreement_reference")
            .and_then(Value::as_str)
            .filter(|v| is_valid_reference(v))
            .unwrap_or_else(|| {
                issues.push("support.agreement_reference".to_owned());
                ""
            })
            .to_owned();
        let contact_email = s
            .get("contact_email")
            .and_then(Value::as_str)
            .and_then(is_valid_email)
            .unwrap_or_else(|| {
                issues.push("support.contact_email".to_owned());
                String::new()
            });
        DraftSupport {
            agreement_reference,
            contact_email,
        }
    } else {
        issues.push("support".to_owned());
        DraftSupport {
            agreement_reference: String::new(),
            contact_email: String::new(),
        }
    };

    let licence = parse_licence(obj, &mut issues);

    if !issues.is_empty() {
        let mut deduped = Vec::new();
        for f in issues {
            if !deduped.contains(&f) {
                deduped.push(f);
            }
        }
        return Err(AcademyError::new(
            "academy_draft_invalid",
            format!("Invalid draft fields: {}", deduped.join(", ")),
        ));
    }

    Ok(AcademyCustomerDraft {
        version: 1,
        request_id,
        purpose,
        legal_customer_name,
        branding,
        initial_administrator,
        target,
        preferences,
        smtp_mode,
        backup_retention_days,
        support,
        licence,
    })
}
