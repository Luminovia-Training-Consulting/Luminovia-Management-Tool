//! Versioned public branding edits without reading image bytes from storage.
use super::{BAD, CONFLICT, DENIED, Gate, Result, lock};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveAcademyWhiteLabelInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct WhiteLabel {
    p_expected_brand_version: Option<i32>,
    p_expected_links_version: Option<i32>,
    #[serde(deserialize_with = "present")]
    p_name: Option<String>,
    #[serde(deserialize_with = "present")]
    p_short_name: Option<String>,
    #[serde(deserialize_with = "present")]
    p_theme_color: Option<String>,
    #[serde(deserialize_with = "present")]
    p_support_url: Option<String>,
    #[serde(deserialize_with = "present")]
    p_privacy_url: Option<String>,
    #[serde(deserialize_with = "present")]
    p_legal_url: Option<String>,
    #[serde(deserialize_with = "present")]
    p_terms_url: Option<String>,
}

fn present<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(input)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ClearAcademyBrandAssetInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Clear {
    p_expected_version: Option<i32>,
}

struct Admin {
    id: String,
    installation: String,
    edition: String,
}

async fn admin(db: &mut PgConnection) -> Result<Admin> {
    lock(db, Gate::BrandingInstallation).await?;
    lock(db, Gate::BrandingActor).await?;
    dao::admin(db).await
}

async fn audit(
    db: &mut PgConnection,
    actor: &Admin,
    action: &str,
    installation: bool,
    details: Value,
) -> Result<()> {
    // The private audit retains the original field order. The activity feed
    // receives only deduplicated setup keys, never values or arbitrary JSON.
    let fields = if action == "academy.white_label.changed" {
        let mut names: Vec<&str> = details
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|key| {
                matches!(
                    *key,
                    "name"
                        | "short_name"
                        | "theme_color"
                        | "support_url"
                        | "privacy_url"
                        | "legal_url"
                        | "terms_url"
                )
            })
            .collect();
        names.sort_unstable();
        names.dedup();
        (!names.is_empty()).then_some(names)
    } else {
        None
    };
    dao::audit(
        db,
        &actor.id,
        action,
        installation.then_some(actor.installation.as_str()),
        details.to_string(),
        fields,
    )
    .await
}

pub(super) async fn save(db: &mut PgConnection, input: WhiteLabel) -> Result<Value> {
    let actor = admin(db).await?;
    let expected_brand = input
        .p_expected_brand_version
        .filter(|v| *v >= 0)
        .ok_or(BAD)?;
    let expected_links = input
        .p_expected_links_version
        .filter(|v| *v >= 0)
        .ok_or(BAD)?;
    let (mut brand_version, brand) = dao::brand(db).await?;
    let (mut links_version, links) = dao::links(db).await?;
    let color = input.p_theme_color.as_deref().map(str::to_lowercase);
    let brand_values = [
        ("name", input.p_name.as_deref().map(|s| s.trim_matches(' '))),
        (
            "short_name",
            input.p_short_name.as_deref().map(|s| s.trim_matches(' ')),
        ),
        ("theme_color", color.as_deref()),
    ];
    let link_values = [
        ("support_url", input.p_support_url.as_deref()),
        ("privacy_url", input.p_privacy_url.as_deref()),
        ("legal_url", input.p_legal_url.as_deref()),
        ("terms_url", input.p_terms_url.as_deref()),
    ];
    let mut changed = Vec::new();
    for ((column, value), old) in brand_values.into_iter().zip(&brand) {
        if old.as_deref() != value {
            changed.push(column);
        }
    }
    let brand_changes = changed.len();
    for ((column, value), old) in link_values.into_iter().zip(&links) {
        if old.as_deref() != value {
            changed.push(column);
        }
    }
    let replay = changed.is_empty()
        && (0..=1).contains(&(i64::from(brand_version) - i64::from(expected_brand)))
        && (0..=1).contains(&(i64::from(links_version) - i64::from(expected_links)));
    if !replay {
        if brand_version != expected_brand || links_version != expected_links {
            return Err(CONFLICT);
        }
        if brand_changes > 0 {
            brand_version = brand_version.checked_add(1).ok_or(CONFLICT)?;
            dao::save_brand(db, brand_version, brand_values.map(|(_, value)| value)).await?;
            audit(
                db,
                &actor,
                "academy.branding.changed",
                false,
                json!({"version":brand_version,"using_release_defaults":input.p_name.is_none()}),
            )
            .await?;
        }
        if changed.len() > brand_changes {
            if actor.edition == "internal" {
                return Err(DENIED);
            }
            links_version = links_version.checked_add(1).ok_or(CONFLICT)?;
            dao::save_links(db, links_version, link_values.map(|(_, value)| value)).await?;
            audit(
                db,
                &actor,
                "academy.brand_links.changed",
                false,
                json!({"version":links_version}),
            )
            .await?;
        }
        audit(
            db,
            &actor,
            "academy.white_label.changed",
            true,
            json!({"fields":changed}),
        )
        .await?;
    }
    Ok(json!({
        "branding":{"installation_id":actor.installation,"version":brand_version,
            "name":brand_values[0].1,"short_name":brand_values[1].1,"theme_color":brand_values[2].1},
        "links":{"installation_id":actor.installation,"version":links_version,
            "support_url":link_values[0].1,"privacy_url":link_values[1].1,"legal_url":link_values[2].1,"terms_url":link_values[3].1},
    }))
}

pub(super) async fn clear_logo(db: &mut PgConnection, input: Clear) -> Result<Value> {
    clear(db, input, false).await
}

pub(super) async fn clear_icon(db: &mut PgConnection, input: Clear) -> Result<Value> {
    clear(db, input, true).await
}

async fn clear(db: &mut PgConnection, input: Clear, icon: bool) -> Result<Value> {
    let actor = admin(db).await?;
    let expected = input.p_expected_version.filter(|v| *v >= 0).ok_or(BAD)?;
    let action = if icon {
        "academy.pwa_icon.changed"
    } else {
        "academy.logo.changed"
    };
    let next = expected.checked_add(1).ok_or(CONFLICT)?;
    let version = dao::clear(db, icon, next, expected)
        .await?
        .ok_or(CONFLICT)?;
    audit(
        db,
        &actor,
        action,
        false,
        json!({"version":version,"using_release_default":true}),
    )
    .await?;
    if !matches!(
        actor.edition.as_str(),
        "customer-managed" | "customer-self-hosted"
    ) && (icon || actor.edition != "internal")
    {
        return Ok(Value::Null);
    }
    if icon {
        return Ok(json!({"installation_id":actor.installation,"version":version,"custom":false}));
    }
    Ok(json!({"installation_id":actor.installation,"version":version,"png_base64":null}))
}
