//! Draft versions, immutable publications and replay-safe management receipts.
use super::*;
mod wire_read_dao;
pub use wire_read_dao::{announcement_activity_hooks, announcement_archive_activity_hooks};
fn empty() -> Value {
    json!({})
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ManageAnnouncementInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_id: Option<String>,
    p_request_id: String,
    p_expected_version: i32,
    p_action: String,
    #[serde(default = "empty")]
    #[cfg_attr(
        feature = "ts-bindings",
        ts(type = "AnnouncementDraftPayload | Record<string, never>", optional)
    )]
    p_payload: Value,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AnnouncementDraftPayload"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Draft {
    title_de: String,
    title_en: String,
    body_de: String,
    body_en: String,
    important: bool,
    audience_roles: Vec<String>,
    starts_at: String,
    ends_at: String,
    time_zone: String,
}
async fn save(db: &mut PgConnection, key: &str, version: i32, payload: Value) -> Result<()> {
    let mut d: Draft = serde_json::from_value(payload).map_err(|_| BAD)?;
    let roles = &mut d.audience_roles;
    roles.sort();
    if roles.len() > 6
        || roles.windows(2).any(|x| x[0] == x[1])
        || roles.iter().any(|r| {
            !matches!(
                r.as_str(),
                "admin" | "management" | "senior_lecturer" | "lecturer" | "client" | "participant"
            )
        })
    {
        return Err(BAD);
    }
    let starts = d.starts_at.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
    let ends = d.ends_at.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
    if starts >= ends || !crate::invoice_repository::period::known_zone(&d.time_zone) {
        return Err(BAD);
    }
    let revision = wire_read_dao::save_revision(
        db,
        wire_read_dao::RevisionArgs {
            key,
            version,
            title_de: d.title_de.trim_matches(' '),
            title_en: d.title_en.trim_matches(' '),
            body_de: d.body_de.trim_matches(' '),
            body_en: d.body_en.trim_matches(' '),
            important: d.important,
            roles: roles.clone(),
            starts: starts.to_string(),
            ends: ends.to_string(),
            zone: d.time_zone,
        },
    )
    .await?;
    crate::invoice_repository::support_changes_dao::draft(
        db,
        key,
        &revision,
        version,
        crate::invoice_repository::period::write_time(),
    )
    .await?;
    Ok(())
}
async fn publish(
    db: &mut PgConnection,
    key: &str,
    draft: &str,
    version: i32,
    next: i32,
) -> Result<()> {
    let (roles, important, starts, ends) =
        wire_read_dao::revision(db, draft, key).await?.ok_or(BAD)?;
    let now = jiff::Timestamp::now();
    if roles.iter().any(|x| x == "owner")
        || crate::invoice_repository::period::stamp(&starts)? > now
        || crate::invoice_repository::period::stamp(&ends)? <= now
    {
        return Err(BAD);
    }
    wire_read_dao::publish_revision(db, draft).await?;
    let updated =
        wire_read_dao::update_publication(db, draft, key, next, version, now.to_string()).await?;
    if updated.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    if important {
        crate::invoice_repository::notification_create::Notice::Broadcast
            .insert(db, draft)
            .await?;
    }
    Ok(())
}

pub(super) async fn manage(db: &mut PgConnection, p: Input) -> Result<Value> {
    if !lock(db).await?.1 {
        return Err(DENIED);
    }
    let token = id(&p.p_request_id)?;
    let target = p.p_id.as_deref().map(id).transpose()?;
    let version = p.p_expected_version;
    let action = p.p_action.as_str();
    if version < 0
        || !matches!(action, "save" | "publish" | "archive" | "recover")
        || !p.p_payload.is_object()
        || action != "save" && p.p_payload != empty()
    {
        return Err(BAD);
    }
    let signature =
        json!({"id":target,"action":action,"version":version,"payload":p.p_payload}).to_string();
    crate::invoice_repository::context_dao::Lock::actor("announcement-request:", &token)
        .acquire(&mut *db)
        .await?;
    let prior = wire_read_dao::prior(db, &token, &signature).await?;
    if let Some((matches, raw)) = prior {
        return if matches { decode(&raw) } else { Err(BAD) };
    }
    let (key, archived, draft, current) = if let Some(key) = target {
        let (before, archived, draft, current): (i32, bool, Option<String>, Option<String>) =
            crate::invoice_repository::projection_dao::assist_edit_notices_for_id(&key)
                .record_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        if before != version {
            return Err(ReadError::Conflict);
        }
        (key, archived, draft, current)
    } else {
        if action != "save" || version != 0 {
            return Err(BAD);
        }
        let key = wire_read_dao::create(db).await?;
        (key, false, None, None)
    };
    let next = version.checked_add(1).ok_or(ReadError::TooLarge)?;
    let event = match action {
        "save" if !archived => {
            save(db, &key, next, p.p_payload).await?;
            "announcement.draft_saved"
        }
        "publish" if !archived && draft != current => {
            publish(db, &key, draft.as_deref().ok_or(BAD)?, version, next).await?;
            "announcement.published"
        }
        "archive" if !archived => {
            wire_read_dao::archive_state(
                db,
                &key,
                next,
                true,
                crate::invoice_repository::period::write_time(),
            )
            .await?;
            "announcement.archived"
        }
        "recover" if archived => {
            wire_read_dao::archive_state(
                db,
                &key,
                next,
                false,
                crate::invoice_repository::period::write_time(),
            )
            .await?;
            "announcement.recovered"
        }
        _ => return Err(BAD),
    };
    audit(db, event, &key).await?;
    let result = bulletins::record(db, &key).await?;
    crate::invoice_repository::insert_dao::assist_edit_requests(
        db,
        &token,
        &signature,
        &result.to_string(),
    )
    .await?;
    Ok(result)
}
