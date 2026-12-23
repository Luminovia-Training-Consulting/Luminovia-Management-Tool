use super::{BAD, CONFLICT, DENIED, Empty, Gate, Result, lock};
#[path = "personal/dao.rs"]
mod dao;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademySaveAppearanceInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Appearance {
    p_patch: Value,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademySaveDisplayNameInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Name {
    p_display_name: Option<String>,
}

async fn current(db: &mut PgConnection) -> Result<(String, Value)> {
    let (display_name, locale, theme, version) = dao::current(db).await?;
    Ok((
        display_name,
        json!({"language":locale,"theme":theme.as_deref().unwrap_or("system"),"version":version.unwrap_or(0)}),
    ))
}

pub(super) async fn read(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (name, appearance) = current(db).await?;
    Ok(json!({"display_name":name,"appearance":appearance}))
}

async fn write_lock(db: &mut PgConnection) -> Result<()> {
    lock(db, Gate::PersonalInstallation).await?;
    lock(db, Gate::PersonalAccount).await?;
    dao::roles(db).await?;
    lock(db, Gate::PersonalActor).await?;
    Ok(())
}

pub(super) async fn name(db: &mut PgConnection, input: Name) -> Result<Value> {
    write_lock(db).await?;
    let value = input
        .p_display_name
        .as_deref()
        .ok_or(BAD)?
        .trim_matches(' ');
    if !(1..=120).contains(&value.chars().count()) || value.contains('\0') {
        return Err(BAD);
    }
    let display_name = dao::save_name(db, value).await?.ok_or(DENIED)?;
    Ok(json!(display_name))
}

pub(super) async fn appearance(db: &mut PgConnection, input: Appearance) -> Result<Value> {
    write_lock(db).await?;
    let patch = input.p_patch.as_object().ok_or(BAD)?;
    if patch.is_empty()
        || patch
            .keys()
            .any(|key| !matches!(key.as_str(), "language" | "theme"))
    {
        return Err(BAD);
    }
    let language = patch
        .get("language")
        .map(|v| v.as_str().filter(|s| matches!(*s, "de" | "en")).ok_or(BAD))
        .transpose()?;
    let theme = patch
        .get("theme")
        .map(|v| {
            v.as_str()
                .filter(|s| matches!(*s, "system" | "light" | "dark"))
                .ok_or(BAD)
        })
        .transpose()?;
    dao::ensure_ui(db).await?;
    let (current_theme, current_version) = dao::ui(db).await?;
    let version = current_version.checked_add(1).ok_or(CONFLICT)?;
    let choice = theme.unwrap_or(&current_theme);
    dao::update_ui(db, choice, version, &jiff::Timestamp::now().to_string()).await?;
    if let Some(language) = language {
        dao::save_language(db, language).await?;
    }
    Ok(current(db).await?.1)
}
