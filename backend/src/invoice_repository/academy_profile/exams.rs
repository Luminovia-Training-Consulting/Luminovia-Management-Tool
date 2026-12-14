use super::{DENIED, Result, context, uuid};
use crate::invoice_repository::records::instant;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Course {
    p_run_id: Option<String>,
}

pub(super) async fn options(db: &mut PgConnection, input: Course) -> Result<Value> {
    let course = uuid(input.p_run_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.academy_exam_course", &course).await?;
    sqlx::query("select id from private.academy_exam_target")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let rows = sqlx::query(
        "select v.id::text,v.name,v.version,v.created_at::text from private.academy_exam_candidates v
         order by v.created_at desc,v.id limit 50",
    ).fetch_all(db).await?;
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
