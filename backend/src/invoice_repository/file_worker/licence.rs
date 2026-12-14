//! The caller pins the installation and route before the first read. Read
//! and write periods differ: grace only extends access to existing assets.
//! The storage views still enforce the live deadline on the actual path read.
use super::*;
use crate::invoice_repository::period::stamp;
use jiff::Timestamp;
use sqlx::postgres::PgRow;

pub(super) struct Licence {
    pub edition: String,
    pub active: bool,
    pub readable: bool,
}

fn date(row: &PgRow, field: &str) -> Result<Option<Timestamp>> {
    row.try_get::<Option<&str>, _>(field)?
        .map(|value| match value {
            "-infinity" => Ok(Timestamp::MIN),
            "infinity" => Ok(Timestamp::MAX),
            _ => stamp(value),
        })
        .transpose()
        .map_err(|_| DENIED)
}

pub(super) async fn load(db: &mut PgConnection) -> Result<Licence> {
    let row = sqlx::query(
        "select edition,route,release_matches,licence_starts_at::text,licence_expires_at::text,
         licence_grace_until::text,statement_timestamp()::text as observed
         from private.file_worker_installation",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    let edition: String = row.try_get("edition")?;
    if edition == "internal" {
        return Ok(Licence {
            edition,
            active: true,
            readable: true,
        });
    }
    let mut decision = Licence {
        edition,
        active: false,
        readable: false,
    };
    // Never couple lease release, reporting a failed scan, or auditing
    // to a parseable subscription period.
    if !matches!(
        row.try_get::<&str, _>("route")?,
        "complete_document_upload"
            | "file_evidence_metadata"
            | "learning_file_storage_path"
            | "course_submission_storage_path"
    ) || row.try_get::<Option<bool>, _>("release_matches")? != Some(true)
    {
        return Ok(decision);
    }
    let now = date(&row, "observed")?.ok_or(DENIED)?;
    if date(&row, "licence_starts_at")?.is_some_and(|at| at <= now) {
        decision.active = date(&row, "licence_expires_at")?.is_some_and(|at| now < at);
        decision.readable =
            decision.active || date(&row, "licence_grace_until")?.is_some_and(|at| now < at);
    }
    Ok(decision)
}
