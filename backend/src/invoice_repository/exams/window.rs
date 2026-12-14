//! The workbook and file-access endpoint both honor the latest extension
//! for this learner. No storage key or exam file is read during preflight.
use super::{DENIED, PgConnection, Result, extend, stamp, utc};

pub(in crate::invoice_repository) enum Source {
    Workspace,
    File,
}
pub(in crate::invoice_repository) async fn bind(
    db: &mut PgConnection,
    source: Source,
) -> Result<()> {
    let facts = match source {
        Source::Workspace => {
            "select w::text,w.ends_at::text,w.extra_minutes from private.ws_exam_window w"
        }
        Source::File => {
            "select w::text,w.ends_at::text,w.extra_minutes from private.access_file_exam_window w"
        }
    };
    let row = sqlx::query_as::<_, (String, String, i32)>(facts)
        .fetch_optional(&mut *db)
        .await?;
    if let Some((snapshot, base, minutes)) = row {
        if !(1..=480).contains(&minutes) {
            return Err(DENIED);
        }
        let until = extend(stamp(&base)?, minutes)?;
        sqlx::query("select set_config('luminovia.exam_window_key',$1,true),set_config('luminovia.exam_window_end',$2,true)")
          .bind(snapshot).bind(utc(until)).execute(db).await?;
    }
    Ok(())
}
