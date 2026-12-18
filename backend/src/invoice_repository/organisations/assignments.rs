//! List the company's own linked positions with the same change prerequisites
//! as the request desk. Confirmed staff identities and prices stay private.
use super::{DENIED, Result, context, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Course {
    p_course_run_id: Option<String>,
}

pub(super) async fn read(db: &mut PgConnection, input: Course) -> Result<Value> {
    let key = uuid(input.p_course_run_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.organisation_target", &key).await?;
    let _archived: bool = crate::invoice_repository::projection_dao::organisation_company_course()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let rows = super::dao::jobs(db).await?;
    let jobs = rows
        .into_iter()
        .map(|row| {
            Ok(json!({
                "id": row.try_get::<&str, _>("id")?,
                "title": row.try_get::<&str, _>("title")?,
                "can_request_change": false,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Value::Array(jobs))
}
