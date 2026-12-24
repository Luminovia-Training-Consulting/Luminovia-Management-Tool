use super::*;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseChatProtectionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Read {
    p_run_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCourseChatProtectionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    #[cfg_attr(feature = "ts-bindings", ts(type = "string | null"))]
    p_run_id: Value,
    p_global: bool,
    p_enabled: bool,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ResolveParticipantChatOriginInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Origin {
    p_room: String,
    p_user: String,
    p_independent: bool,
}
struct Scope {
    org: Option<String>,
    admin: bool,
    writable: bool,
    internal: bool,
}
async fn context(db: &mut PgConnection, run: Option<String>, global: bool) -> Result<Scope> {
    local_context!(&mut *db,
        "discussion_run" => run.as_deref().map(id).transpose()?.unwrap_or_default(),
        "discussion_global" => global.to_string(),
    )
    .await?;
    let (org, admin, writable, internal) =
        crate::invoice_repository::projection_dao::discussion_protection()
            .record_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok(Scope {
        org,
        admin,
        writable,
        internal,
    })
}
async fn state(db: &mut PgConnection, c: Scope) -> Result<Value> {
    let settings = dao::settings(db, c.org.is_some()).await?;
    let (enabled, version) = settings.platform.ok_or(INVALID)?;
    let global = if c.admin {
        json!({"enabled":enabled,"version":version})
    } else {
        Value::Null
    };
    let company = if c.org.is_some() {
        let (enabled, version) = settings.company.unwrap_or((false, 0));
        json!({"enabled":enabled,"version":version})
    } else {
        Value::Null
    };
    Ok(json!({"global":global,"company":company,"global_enforced":enabled,"can_write":c.writable}))
}
pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let c = context(db, p.p_run_id, false).await?;
    state(db, c).await
}
pub(super) async fn change(db: &mut PgConnection, p: Change) -> Result<Value> {
    let run = optional(p.p_run_id)?;
    if p.p_expected_version < 0 || (!p.p_global && run.is_none()) {
        return Err(BAD);
    }
    let c = context(db, run, p.p_global).await?;
    if !c.internal {
        require(
            db,
            crate::invoice_repository::row_dao::discussion_identity(),
        )
        .await?;
    }
    if c.org.is_some() {
        require(
            db,
            crate::invoice_repository::row_dao::discussion_run_share(),
        )
        .await?;
        company(db, c.internal).await?;
    }
    actor(db).await?;
    if !c.admin {
        require(db, crate::invoice_repository::row_dao::discussion_client()).await?;
    }
    let target = if p.p_global {
        None
    } else {
        Some(c.org.as_deref().ok_or(DENIED)?)
    };
    dao::ensure_setting(db, target).await?;
    let (enabled, version): (bool, i32) =
        crate::invoice_repository::projection_dao::discussion_change()
            .record_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if version != p.p_expected_version {
        if p.p_expected_version.checked_add(1) != Some(version) || enabled != p.p_enabled {
            return Err(STALE);
        }
    } else if enabled != p.p_enabled {
        let update = crate::invoice_repository::mutation_dao::update_discussion_change(
            &mut *db,
            p.p_enabled,
            version,
            version.checked_add(1).ok_or(STALE)?,
        )
        .await?;
        if update.rows_affected() != 1 {
            return Err(STALE);
        }
        audit(
            db,
            "course_chat.protection_changed",
            target,
            json!({"scope":if p.p_global{"global"}else{"company"},"enabled":p.p_enabled}),
        )
        .await?;
    }
    state(db, c).await
}
pub(super) async fn resolve(db: &mut PgConnection, p: Origin) -> Result<Value> {
    let room = id(&p.p_room)?;
    let user = id(&p.p_user)?;
    local_context!(&mut *db,
        "discussion_room" => &room,
        "discussion_user" => &user,
    )
    .await?;
    require(db, crate::invoice_repository::row_dao::discussion_manage()).await?;
    let (owned, assigned, enrolled): (Option<bool>, bool, bool) =
        crate::invoice_repository::projection_dao::discussion_assignment()
            .record_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    let related = assigned || enrolled;
    if !p.p_independent && (owned.unwrap_or(false) || !related) {
        return Err(BAD);
    }
    let updated = crate::invoice_repository::mutation_dao::update_discussion_origin(
        &mut *db,
        p.p_independent,
        related,
    )
    .await?;
    if updated.rows_affected() == 0 {
        crate::invoice_repository::insert_dao::discussion_origin(
            &mut *db,
            &room,
            &user,
            p.p_independent,
            related,
        )
        .await?;
    }
    audit(
        db,
        "chat.membership_origin_resolved",
        Some(&room),
        json!({"user_id":user,"independent":p.p_independent}),
    )
    .await?;
    Ok(Value::Null)
}
