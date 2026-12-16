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
    let mut latest = None;
    {
        let mut rows = super::dao::window_versions(db, &source);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            latest = latest.max(Some(row?));
        }
    }
    local_context!(&mut *db,
        "exam_revision" => latest.map(|rev|rev.to_string()).unwrap_or_default(),
        "exam_window_key" => "",
        "exam_window_end" => "",
    )
    .await?;
    if latest.is_none() {
        return Ok(());
    }
    let row = super::dao::window(db, &source).await?;
    if let Some((snapshot, base, minutes)) = row {
        if !(1..=480).contains(&minutes) {
            return Err(DENIED);
        }
        let until = extend(stamp(&base)?, minutes)?;
        local_context!(db,
            "exam_window_key" => snapshot,
            "exam_window_end" => utc(until),
        )
        .await?;
    }
    Ok(())
}
