use super::*;
use crate::invoice_repository::write_limits::Rate;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReportForumPostInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Report {
    p_post_id: String,
    p_reason: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ResolveForumReportInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Resolve {
    p_report_id: String,
    p_resolved: Option<bool>,
}

pub(super) async fn report(db: &mut PgConnection, input: Report) -> Result<Value> {
    let post = id(&input.p_post_id)?;
    let thread = dao::thread(db, &post).await?.ok_or(DENIED)?;
    context(db, &thread, &post).await?;
    let reason = bounded(&input.p_reason, 5, 2000)?;
    author_lock(db).await?;
    let existing: Option<String> =
        crate::invoice_repository::projection_dao::forum_own_cases_for_post_id(&post)
            .scalar_optional(&mut *db)
            .await?;
    if let Some(key) = existing {
        return Ok(Value::String(key));
    }
    if Rate::ForumReport.reached(db, None).await? {
        return Err(LIMIT);
    }
    let result = dao::report(db, &post, reason).await?;
    Ok(Value::String(result))
}

pub(super) async fn resolve(db: &mut PgConnection, input: Resolve) -> Result<Value> {
    moderator(db).await?;
    let status = if input.p_resolved.ok_or(DENIED)? {
        "resolved"
    } else {
        "open"
    };
    let key = id(&input.p_report_id)?;
    local_context!(&mut *db, "forum_report" => &key).await?;
    let changes = crate::invoice_repository::mutation_dao::update_forum_moderate_report(
        &mut *db, status, &key,
    )
    .await?;
    if changes.rows_affected() != 1 {
        return Err(BAD);
    }
    crate::invoice_repository::journal_dao::forum_log_events_forum_report_reviewed(db, &key)
        .await?;
    Ok(Value::Null)
}
