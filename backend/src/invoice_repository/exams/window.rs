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
    // Include zero-minute revisions. A revoked extension must suppress
    // every earlier positive allowance, even on a previously opened file.
    let versions = match source {
        Source::Workspace => "select revision from private.ws_exam_revisions",
        Source::File => "select revision from private.access_file_exam_revisions",
    };
    let mut latest = None;
    {
        let mut rows = sqlx::query_scalar::<_, i32>(versions).fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            latest = latest.max(Some(row?));
        }
    }
    sqlx::query("select set_config('luminovia.exam_revision',$1,true),set_config('luminovia.exam_window_key','',true),set_config('luminovia.exam_window_end','',true)")
        .bind(latest.map(|rev|rev.to_string()).unwrap_or_default()).execute(&mut *db).await?;
    if latest.is_none() {
        return Ok(());
    }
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
