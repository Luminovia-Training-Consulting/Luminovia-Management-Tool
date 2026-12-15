use super::{BAD, CONFLICT, DENIED, Empty, Result, lock};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Appearance {
    p_patch: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Name {
    p_display_name: Option<String>,
}

async fn current(db: &mut PgConnection) -> Result<(String, Value)> {
    let row = sqlx::query(
        "select display_name,locale,theme,version from private.academy_personal_current",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    Ok((
        row.try_get("display_name")?,
        json!({
            "language":row.try_get::<&str,_>("locale")?,
            "theme":row.try_get::<Option<&str>,_>("theme")?.unwrap_or("system"),
            "version":row.try_get::<Option<i32>,_>("version")?.unwrap_or(0),
        }),
    ))
}

pub(super) async fn read(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (name, appearance) = current(db).await?;
    Ok(json!({"display_name":name,"appearance":appearance}))
}

async fn write_lock(db: &mut PgConnection) -> Result<()> {
    lock(
        db,
        "select installation_id from private.academy_personal_write_installation for share",
    )
    .await?;
    lock(
        db,
        "select id from private.academy_personal_write_account for update",
    )
    .await?;
    sqlx::query("select role from private.academy_personal_write_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    lock(db, "select id from private.academy_personal_actor").await?;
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
    let display_name: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_PERSONAL_WRITE_ACCOUNT,
    )
    .bind(value)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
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
    sqlx::query("insert into private.academy_personal_write_ui(user_id) values(auth.uid()) on conflict do nothing")
        .execute(&mut *db).await?;
    let row = sqlx::query("select theme,version from private.academy_personal_write_ui for update")
        .fetch_one(&mut *db)
        .await?;
    let version = row
        .try_get::<i32, _>("version")?
        .checked_add(1)
        .ok_or(CONFLICT)?;
    let choice = theme.unwrap_or(row.try_get("theme")?);
    sqlx::query(
        "update private.academy_personal_write_ui set theme=$1,version=$2,updated_at=$3::text::timestamptz",
    )
    .bind(choice)
    .bind(version).bind(jiff::Timestamp::now().to_string())
    .execute(&mut *db)
    .await?;
    if let Some(language) = language {
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_PERSONAL_WRITE_ACCOUNT_2)
            .bind(language)
            .execute(&mut *db)
            .await?;
    }
    Ok(current(db).await?.1)
}
