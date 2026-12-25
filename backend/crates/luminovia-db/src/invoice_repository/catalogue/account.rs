//! Own-account controls. An avatar points to an exact scanned version. No
//! upload operation or new revision can silently change the displayed image.
use super::*;
use crate::invoice_repository::records::instant;
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CatalogueEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveProfileDisplayNameInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Name {
    p_display_name: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SaveProfileTopicPreferencesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    p_expected_version: i32,
    p_visible: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ProfileAvatarInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Person {
    p_user_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetProfileAvatarInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Version {
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_version_id: Option<String>,
}
async fn lock(db: &mut PgConnection) -> Result<String> {
    crate::invoice_repository::projection_dao::account_write_actor()
        .scalar_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn authenticator(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (mode, privileged): (String, bool) =
        wire_read_dao::authenticator(db).await?.ok_or(DENIED)?;
    Ok(json!(
        privileged && matches!(mode.as_str(), "enrolment" | "required")
    ))
}
pub(super) async fn name(db: &mut PgConnection, p: Name) -> Result<Value> {
    let name = p.p_display_name.trim();
    if name.is_empty() || name.contains('\0') || name.chars().count() > 120 {
        return Err(BAD);
    }
    let saved = super::catalogue_activity_dao::account_name(db, name)
        .await?
        .ok_or(DENIED)?;
    Ok(Value::String(saved))
}
pub(super) async fn topics(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (staff, visible, version): (bool, Option<bool>, Option<i32>) =
        wire_read_dao::topics(db).await?.ok_or(DENIED)?;
    Ok(json!({"can_share":staff,"visible":visible.unwrap_or(true),"version":version.unwrap_or(0)}))
}
pub(super) async fn set_topics(db: &mut PgConnection, p: Choice) -> Result<Value> {
    if p.p_expected_version < 0 {
        return Err(BAD);
    }
    lock(db).await?;
    let next = p.p_expected_version.checked_add(1).ok_or(BAD)?;
    if p.p_visible && topics(db, Empty {}).await?["can_share"] != true {
        return Err(DENIED);
    }
    wire_read_dao::ensure_topics(db).await?;
    let action_at = jiff::Timestamp::now().to_string();
    crate::invoice_repository::mutation_dao::update_account_write_topics(
        &mut *db,
        p.p_visible,
        next,
        p.p_expected_version,
        &action_at,
    )
    .await?
    .ok_or(STALE)?;
    topics(db, Empty {}).await
}
fn png(row: &PgRow) -> Result<bool> {
    Ok(text(row, "mime_type")? == "image/png"
        && (1..=2_097_152).contains(&row.try_get::<i64, _>("size_bytes")?))
}
pub(super) async fn avatar(db: &mut PgConnection, p: Person) -> Result<Value> {
    let r = wire_read_dao::avatar(db, &id(&p.p_user_id)?)
        .await?
        .ok_or(DENIED)?;
    if let Some(key) = r.try_get::<Option<&str>, _>("version_id")?
        && png(&r)?
    {
        return Ok(json!({"version_id":key,"updated_at":instant(text(&r,"updated_at")?)?}));
    }
    Ok(Value::Null)
}
pub(super) async fn set_avatar(db: &mut PgConnection, p: Version) -> Result<Value> {
    let target = p.p_version_id.as_deref().map(id).transpose()?;
    let owner = lock(db).await?;
    let previous = wire_read_dao::lock_avatar(db).await?;
    if let Some(key) = &target {
        let row = wire_read_dao::lock_png(db, key).await?.ok_or(DENIED)?;
        if !png(&row)? {
            return Err(DENIED);
        }
    }
    if target != previous {
        let action = if let Some(key) = &target {
            if previous.is_none() {
                crate::invoice_repository::insert_dao::account_write_avatar(&mut *db, key).await?;
            } else {
                let action_at = jiff::Timestamp::now().to_string();
                crate::invoice_repository::mutation_dao::update_account_write_avatar(
                    &mut *db, key, &action_at,
                )
                .await?
                .ok_or(STALE)?;
            }
            "profile.avatar_selected"
        } else {
            wire_read_dao::clear_avatar(db).await?.ok_or(STALE)?;
            "profile.avatar_removed"
        };
        crate::invoice_repository::journal_dao::account_write_audit(
            &mut *db,
            action,
            &(json!({"version_id":target}).to_string()),
        )
        .await?;
    }
    avatar(db, Person { p_user_id: owner }).await
}
