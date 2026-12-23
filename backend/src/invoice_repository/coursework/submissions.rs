use super::*;
mod wire_read_dao;
pub use wire_read_dao::{submission_intake_hooks, withdraw_submission_signature};
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseSubmissionsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Read {
    p_run_id: String,
    p_after: Option<String>,
}
pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let s = Scope::load(db, &p.p_run_id, false).await?;
    let manage = s.writable && (s.manager || s.client);
    let enabled = s.writable && s.intake;
    let upload = enabled && s.learner && s.enrolled;
    let key = p.p_after.as_deref().map(id).transpose()?;
    let before = if let Some(k) = &key {
        Some(
            crate::invoice_repository::projection_dao::coursework_cursor_for_id(k)
                .scalar_optional::<String>(&mut *db)
                .await?
                .ok_or(DENIED)?,
        )
    } else {
        None
    };
    let rows = review_dao::files(db, before.zip(key)).await?;
    let mut entries = Vec::new();
    for r in rows.iter().take(50) {
        entries.push(json!({"version_id":text(r,"id")?,"name":text(r,"original_name")?,"size_bytes":r.try_get::<i64,_>("size_bytes")?,
            "submitted_at":instant(text(r,"created_at")?)?,"participant":optional(r,"participant")?,"can_withdraw":manage||(upload&&flag(r,"own")?)}));
    }
    let next = if rows.len() > 50 {
        Some(text(&rows[49], "id")?)
    } else {
        None
    };
    Ok(
        json!({"enabled":enabled,"can_manage":manage,"can_upload":upload,"entries":entries,"next":next}),
    )
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCourseSubmissionsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    p_run_id: String,
    p_enabled: bool,
}
pub(super) async fn set(db: &mut PgConnection, p: Settings) -> Result<Value> {
    let s = Scope::load(db, &p.p_run_id, true).await?;
    if !(s.manager || s.client) {
        return Err(DENIED);
    }
    let change = wire_read_dao::update_settings(db, p.p_enabled).await?;
    if change.rows_affected() == 0 {
        wire_read_dao::create_settings(db, &s.run, p.p_enabled).await?;
    }
    audit(
        db,
        if p.p_enabled {
            "course_submissions.enabled"
        } else {
            "course_submissions.disabled"
        },
        &s.run,
        None,
    )
    .await?;
    Ok(json!(p.p_enabled))
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WithdrawCourseSubmissionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Withdraw {
    p_run_id: String,
    p_version_id: String,
}
pub(super) async fn withdraw(db: &mut PgConnection, p: Withdraw) -> Result<Value> {
    let s = Scope::load(db, &p.p_run_id, true).await?;
    let key = id(&p.p_version_id)?;
    setting(db, "file", &key).await?;
    if !s.manager {
        if s.client {
            let owner: String = crate::invoice_repository::projection_dao::cw_remove_uploader()
                .scalar_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            if owner != s.actor {
                subject(db, &owner).await?;
            }
        } else {
            if !s.intake {
                return Err(DENIED);
            }
            s.upload(db).await?;
        }
    }
    let change =
        wire_read_dao::withdraw(db, crate::invoice_repository::period::write_time()).await?;
    if change.rows_affected() != 1 {
        return Err(DENIED);
    }
    audit(db, "course_submissions.withdrawn", &key, None).await?;
    Ok(json!(true))
}
