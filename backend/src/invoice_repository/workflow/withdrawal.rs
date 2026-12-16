use super::{DENIED, Result, STALE, context, id};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgConnection;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Withdraw {
    p_comment_id: Option<String>,
    p_version: Option<i32>,
}

pub(super) async fn withdraw(db: &mut PgConnection, input: Withdraw) -> Result<Value> {
    let key = id(input.p_comment_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.comment_id", &key).await?;
    let (body, version, withdrawn) = super::dao::lock_comment(db, &key).await?;
    if input.p_version != Some(version) {
        return Err(STALE);
    }
    if withdrawn {
        return Ok(Value::Null);
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    let at = jiff::Timestamp::now().to_string();
    super::dao::withdraw(db, &key, body, version, next, at).await?;
    crate::invoice_repository::journal_dao::workflow_comment_audit(db, &key).await?;
    Ok(Value::Null)
}
