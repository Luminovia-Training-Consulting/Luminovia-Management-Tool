//! Select only reminder recipients whose current account and channel settings
//! permit delivery. The database view remains the scoped source of truth.
use super::super::ReadError;
use sqlx::{PgConnection, Row};
use std::collections::HashSet;

type Result<T> = std::result::Result<T, ReadError>;

pub(super) async fn enqueue(db: &mut PgConnection, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut requested: HashSet<&str> = ids.iter().map(String::as_str).collect();
    if requested.len() != ids.len() {
        return Err(ReadError::Invalid);
    }
    let rows = sqlx::query(
        "select id::text,email_enabled,version,recipient_roles,verified,active,reminders,push_enabled,
         email_choice::text,push_choice::text from private.relay_due_choices
         where id=any($1::text[]::uuid[])",
    )
    .bind(ids)
    .fetch_all(&mut *db)
    .await?;
    let mut emails = Vec::new();
    let mut devices = Vec::new();
    for row in rows {
        let id: String = row.try_get("id")?;
        if !requested.remove(id.as_str()) {
            return Err(ReadError::Invalid);
        }
        let email_enabled: Option<bool> = row.try_get("email_enabled")?;
        let version: Option<i32> = row.try_get("version")?;
        let recipient_roles: Vec<String> = row.try_get("recipient_roles")?;
        let verified: bool = row.try_get("verified")?;
        let active: bool = row.try_get("active")?;
        let reminders = row
            .try_get::<Option<bool>, _>("reminders")?
            .unwrap_or(false);
        let push_enabled: bool = row.try_get("push_enabled")?;
        let email_choice: Option<String> = row.try_get("email_choice")?;
        let push_choice: Option<String> = row.try_get("push_choice")?;
        let operational = super::operational(&recipient_roles);
        let email_allowed = super::email_enabled(email_enabled == Some(true), version, operational);
        let email = active
            && verified
            && reminders
            && email_allowed
            && email_choice.as_deref() != Some("false");
        let push = active && reminders && push_enabled && push_choice.as_deref() != Some("false");
        if email {
            emails.push(id.clone());
        }
        if push {
            devices.push(id);
        }
    }
    if !requested.is_empty() {
        return Err(ReadError::Invalid);
    }
    if !emails.is_empty() {
        sqlx::query(crate::reminder_sql::EMAIL)
            .bind(&emails)
            .execute(&mut *db)
            .await?;
    }
    if !devices.is_empty() {
        sqlx::query(crate::reminder_sql::PUSH)
            .bind(&devices)
            .execute(db)
            .await?;
    }
    Ok(())
}
