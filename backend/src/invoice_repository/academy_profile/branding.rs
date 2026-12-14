//! Versioned public branding edits without reading image bytes from storage.
use super::{BAD, CONFLICT, DENIED, Result, lock};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WhiteLabel {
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
#[serde(deny_unknown_fields)]
pub(super) struct Clear {
    p_expected_version: Option<i32>,
}

struct Admin {
    id: String,
    installation: String,
    edition: String,
}

async fn admin(db: &mut PgConnection) -> Result<Admin> {
    lock(
        db,
        "select installation_id from private.academy_brand_mutate_installation for share",
    )
    .await?;
    lock(
        db,
        "select id from private.academy_brand_mutate_actor for share",
    )
    .await?;
    sqlx::query("select role from private.academy_brand_mutate_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    let row = sqlx::query(
        "select id::text,installation_id::text,edition from private.academy_brand_admin",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    Ok(Admin {
        id: row.try_get("id")?,
        installation: row.try_get("installation_id")?,
        edition: row.try_get("edition")?,
    })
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
    sqlx::query(crate::admin_activity::ACADEMY_BRAND_MUTATE_AUDIT)
        .bind(&actor.id)
        .bind(action)
        .bind(installation.then_some(actor.installation.as_str()))
        .bind(details.to_string())
        .bind(fields)
        .execute(db)
        .await?;
    Ok(())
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
    let brand = sqlx::query("select version,name,short_name,theme_color from private.academy_brand_mutate_name for update")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let links = sqlx::query("select version,support_url,privacy_url,legal_url,terms_url from private.academy_brand_mutate_links for update")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let mut brand_version: i32 = brand.try_get("version")?;
    let mut links_version: i32 = links.try_get("version")?;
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
    for (column, value) in brand_values {
        if brand.try_get::<Option<&str>, _>(column)? != value {
            changed.push(column);
        }
    }
    let brand_changes = changed.len();
    for (column, value) in link_values {
        if links.try_get::<Option<&str>, _>(column)? != value {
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
            sqlx::query("update private.academy_brand_mutate_name set version=$1,name=$2,short_name=$3,theme_color=$4")
                .bind(brand_version).bind(brand_values[0].1).bind(brand_values[1].1).bind(brand_values[2].1)
                .execute(&mut *db).await?;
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
            links_version = links_version.checked_add(1).ok_or(CONFLICT)?;
            sqlx::query("update private.academy_brand_mutate_links set version=$1,support_url=$2,privacy_url=$3,legal_url=$4,terms_url=$5")
                .bind(links_version).bind(link_values[0].1).bind(link_values[1].1).bind(link_values[2].1).bind(link_values[3].1)
                .execute(&mut *db).await?;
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
    let (query, action) = if icon {
        ("update private.academy_brand_mutate_icon set version=$1,icon_192=null,icon_512=null,maskable_512=null,scanners=null
          where version=$2 returning version","academy.pwa_icon.changed")
    } else {
        (
            "update private.academy_brand_mutate_logo set version=$1,png=null,scanner=null
          where version=$2 returning version",
            "academy.logo.changed",
        )
    };
    let next = expected.checked_add(1).ok_or(CONFLICT)?;
    let version: i32 = sqlx::query_scalar(query)
        .bind(next)
        .bind(expected)
        .fetch_optional(&mut *db)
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
    ) {
        return Ok(Value::Null);
    }
    if icon {
        return Ok(json!({"installation_id":actor.installation,"version":version,"custom":false}));
    }
    Ok(json!({"installation_id":actor.installation,"version":version,"png_base64":null}))
}
