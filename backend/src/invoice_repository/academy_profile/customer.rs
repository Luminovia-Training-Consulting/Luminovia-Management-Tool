//! Internal customer installation setup. Keep the approved deployment metadata
//! shape and settings revision stable across environment and retries.
use super::{BAD, CONFLICT, DENIED, INVALID, Result, context, lock, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    p_organisation_id: Option<String>,
    p_expected_revision: Option<i32>,
    p_settings: Option<Value>,
}

pub(super) async fn save(db: &mut PgConnection, input: Settings) -> Result<Value> {
    let org = uuid(input.p_organisation_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.academy_customer_org", &org).await?;
    if input.p_settings.is_some() {
        lock(
            db,
            "select id from private.academy_customer_mutate_organisation for update",
        )
        .await?;
    } else {
        lock(db, "select id from private.academy_customer_subject").await?;
    }
    let previous =
        sqlx::query("select revision,settings::text from private.academy_customer_mutate_settings")
            .fetch_optional(&mut *db)
            .await?;
    let current = previous
        .as_ref()
        .map(|row| row.try_get::<i32, _>("revision"))
        .transpose()?
        .unwrap_or(0);
    let persisted = previous
        .as_ref()
        .map(|row| {
            let wire: Option<&str> = row.try_get("settings")?;
            wire.map(|json| serde_json::from_str::<Value>(json).map_err(|_| INVALID))
                .transpose()
        })
        .transpose()?
        .flatten();
    let (Some(settings), Some(expected)) = (input.p_settings.as_ref(), input.p_expected_revision)
    else {
        if input.p_settings.is_none() && input.p_expected_revision.is_none() {
            return Ok(json!({"revision":current,"settings":persisted}));
        }
        return Err(BAD);
    };
    if expected < 0 || !valid(settings) {
        return Err(BAD);
    }
    let email = s(&settings["initial_administrator"]["email"]).ok_or(BAD)?;
    context(db, "luminovia.academy_customer_email", email).await?;
    let contact: bool =
        sqlx::query_scalar("select available from private.academy_customer_contact")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if !contact {
        return Err(BAD);
    }
    if persisted.as_ref() == Some(settings) {
        return Ok(json!({"revision":current,"settings":persisted}));
    }
    if current != expected {
        return Err(CONFLICT);
    }
    let revision = current.checked_add(1).ok_or(CONFLICT)?;
    let wire = settings.to_string();
    if previous.is_some() {
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_CUSTOMER_MUTATE_SETTINGS)
            .bind(revision).bind(wire).execute(&mut *db).await?;
    } else {
        sqlx::query(
            crate::invoice_repository::business_activity::CREATED_ACADEMY_CUSTOMER_MUTATE_SETTINGS,
        )
        .bind(&org)
        .bind(revision)
        .bind(wire)
        .execute(&mut *db)
        .await?;
    }
    sqlx::query(
        "insert into private.academy_customer_mutate_audit(actor_id,action,resource_id,details)
        values(auth.uid(),'academy.white_label.changed',$1::text::uuid,'{}'::jsonb)",
    )
    .bind(&org)
    .execute(db)
    .await?;
    Ok(json!({"revision":revision,"settings":settings}))
}

fn s(value: &Value) -> Option<&str> {
    value.as_str()
}

fn keys(value: &Value, required: &[&str], optional: &[&str]) -> bool {
    value.as_object().is_some_and(|o| {
        required.iter().all(|key| o.contains_key(*key))
            && o.keys()
                .all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str()))
    })
}

fn one_of(value: &Value, options: &[&str]) -> bool {
    s(value).is_some_and(|text| options.contains(&text))
}

fn visible(text: &str, limit: usize) -> bool {
    (1..=limit).contains(&text.chars().count())
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>'))
}

fn reference(text: &str) -> bool {
    (1..=120).contains(&text.len())
        && text.as_bytes()[0].is_ascii_alphanumeric()
        && text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b':' | b'/' | b'-'))
}

fn lower_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|c| matches!(c,b'0'..=b'9' | b'a'..=b'f'))
}

fn email(text: &str) -> bool {
    text.chars().count() <= 254
        && !text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>'))
        && text.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && !domain.contains('@')
                && domain
                    .rsplit_once('.')
                    .is_some_and(|(prefix, tld)| !prefix.is_empty() && !tld.is_empty())
        })
}

fn username(text: &str) -> bool {
    let bytes = text.as_bytes();
    (3..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .last()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && bytes.iter().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(*c, b'.' | b'_' | b'-')
        })
}

fn host_origin(origin: &str) -> bool {
    let Some(domain) = origin
        .strip_prefix("https://")
        .filter(|_| origin.len() <= 261)
    else {
        return false;
    };
    let Some((_, last)) = domain.rsplit_once('.') else {
        return false;
    };
    let valid_end = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    last.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && domain.split('.').all(|label| {
            label.len() <= 63
                && label.as_bytes().first().is_some_and(valid_end)
                && label.as_bytes().last().is_some_and(valid_end)
                && label.bytes().all(|c| valid_end(&c) || c == b'-')
        })
        && !["luminovia.org", "example.com", "example.org", "example.net"]
            .iter()
            .any(|blocked| {
                domain == *blocked
                    || domain
                        .strip_suffix(*blocked)
                        .is_some_and(|prefix| prefix.ends_with('.'))
            })
        && ![
            "localhost",
            "local",
            "internal",
            "test",
            "invalid",
            "example",
            "onion",
        ]
        .contains(&last)
}

fn runtime_path(path: &str) -> bool {
    let Some(relative) = path.strip_prefix('/').filter(|_| path.len() <= 240) else {
        return false;
    };
    relative.contains('/')
        && relative.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        })
        && !["/opt/luminovia-portal", "/var/backups/luminovia-complete"]
            .iter()
            .any(|reserved| {
                path == *reserved
                    || path
                        .strip_prefix(*reserved)
                        .is_some_and(|suffix| suffix.starts_with('/'))
                    || reserved
                        .strip_prefix(path)
                        .is_some_and(|suffix| suffix.starts_with('/'))
            })
}

fn valid(value: &Value) -> bool {
    const MAX_SAFE: u64 = 9_007_199_254_740_991;
    let number = |value: &Value, max: u64| value.as_u64().is_some_and(|n| (1..=max).contains(&n));
    let branding = &value["branding"];
    let admin = &value["initial_administrator"];
    let target = &value["target"];
    let preferences = &value["preferences"];
    let support = &value["support"];
    let licence = &value["licence"];
    let limits = &licence["limits"];
    keys(
        value,
        &[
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
        ],
        &[],
    ) && keys(
        branding,
        &[
            "name",
            "short_name",
            "theme",
            "theme_color",
            "approved_assets_reference",
        ],
        &[],
    ) && keys(admin, &["email", "username"], &[])
        && keys(
            target,
            &[
                "edition",
                "portal_origin",
                "domain_status",
                "runtime_directory",
                "host_reference",
                "data_region",
                "tls",
            ],
            &[],
        )
        && keys(preferences, &["locale", "time_zone"], &[])
        && keys(support, &["agreement_reference", "contact_email"], &[])
        && keys(licence, &["release_commit", "limits"], &["lms_package"])
        && keys(
            limits,
            &["seat_count", "storage_bytes", "api_requests_per_minute"],
            &[],
        )
        && value["version"].as_u64() == Some(1)
        && s(&value["request_id"]).is_some_and(|id| {
            id.len() == 36
                && uuid(id).is_ok_and(|normalized| normalized == id)
                && id.as_bytes()[14] == b'4'
                && matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b')
        })
        && value["purpose"] == "customer"
        && s(&value["legal_customer_name"]).is_some_and(|text| visible(text, 120))
        && s(&branding["name"]).is_some_and(|text| visible(text, 72))
        && s(&branding["short_name"]).is_some_and(|text| visible(text, 20))
        && one_of(&branding["theme"], &["light", "dark", "system"])
        && s(&branding["theme_color"])
            .and_then(|color| color.strip_prefix('#'))
            .is_some_and(|hex| lower_hex(hex, 6))
        && s(&branding["approved_assets_reference"]).is_some_and(reference)
        && s(&admin["email"]).is_some_and(email)
        && (admin["username"].is_null() || s(&admin["username"]).is_some_and(username))
        && one_of(
            &target["edition"],
            &["customer-managed", "customer-self-hosted"],
        )
        && s(&target["portal_origin"]).is_some_and(host_origin)
        && one_of(
            &target["domain_status"],
            &["verified-by-operator", "temporary-pending"],
        )
        && s(&target["runtime_directory"]).is_some_and(runtime_path)
        && s(&target["host_reference"]).is_some_and(reference)
        && s(&target["data_region"]).is_some_and(|region| {
            (1..=63).contains(&region.len())
                && region.as_bytes()[0].is_ascii_alphanumeric()
                && region
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        })
        && one_of(&target["tls"], &["acme", "operator-terminated"])
        && one_of(&preferences["locale"], &["de", "en"])
        && s(&preferences["time_zone"]).is_some_and(|zone| {
            (1..=80).contains(&zone.len())
                && zone.as_bytes()[0].is_ascii_alphabetic()
                && zone
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'+' | b'/' | b'-'))
        })
        && one_of(&value["smtp_mode"], &["capture", "provider"])
        && number(&value["backup_retention_days"], MAX_SAFE)
        && s(&support["agreement_reference"]).is_some_and(reference)
        && s(&support["contact_email"]).is_some_and(email)
        && s(&licence["release_commit"])
            .is_some_and(|hash| lower_hex(hash, 40) && !hash.bytes().all(|b| b == b'0'))
        && licence
            .get("lms_package")
            .is_none_or(|value| one_of(value, &["standard", "premium"]))
        && number(&limits["seat_count"], MAX_SAFE)
        && number(&limits["storage_bytes"], MAX_SAFE)
        && number(&limits["api_requests_per_minute"], u64::from(u32::MAX))
}
