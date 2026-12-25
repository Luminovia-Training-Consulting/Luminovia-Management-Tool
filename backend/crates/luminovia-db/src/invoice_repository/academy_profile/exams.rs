use super::{DENIED, Result, context, uuid};
use crate::invoice_repository::records::instant;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "AcademyStudentExamPdfOptionsInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Course {
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_run_id: Option<String>,
}

pub(super) async fn options(db: &mut PgConnection, input: Course) -> Result<Value> {
    let course = uuid(input.p_run_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.academy_exam_course", &course).await?;
    dao::target(db).await?;
    let rows = dao::candidates(db).await?;
    rows.iter()
        .map(|row| {
            Ok(json!({
                "id":row.try_get::<&str,_>("id")?,
                "name":row.try_get::<&str,_>("name")?,
                "version":row.try_get::<i32,_>("version")?,
                "created_at":instant(row.try_get("created_at")?)?,
            }))
        })
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}
