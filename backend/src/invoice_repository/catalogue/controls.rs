//! A takeover waiver changes only the document gate, never role membership,
//! activity or availability. Serialize account changes with the role editor.
#[path = "takeover_dao.rs"]
mod takeover_dao;
use super::*;
#[derive(Deserialize, Clone, Copy)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TakeoverTargetKind"))]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Lecturer,
    Organisation,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TakeoverExemptionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    p_id: String,
    p_kind: Kind,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetTakeoverExemptionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {
    p_id: String,
    p_kind: Kind,
    p_exempt: bool,
    p_expected: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetUserActiveInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Activation {
    p_user_id: String,
    p_active: bool,
}
async fn current(db: &mut PgConnection, key: &str, kind: Kind, write: bool) -> Result<bool> {
    let a = actor(db, Some(key), write, write).await?;
    if !flag(&a, "admin")? && !flag(&a, "owner")? {
        return Err(DENIED);
    }
    takeover_dao::current(db, kind, write).await?.ok_or(DENIED)
}
pub(super) async fn exemption(db: &mut PgConnection, p: Target) -> Result<Value> {
    Ok(Value::Bool(
        current(db, &id(&p.p_id)?, p.p_kind, false).await?,
    ))
}
pub(super) async fn change(db: &mut PgConnection, p: Decision) -> Result<Value> {
    let key = id(&p.p_id)?;
    let before = current(db, &key, p.p_kind, true).await?;
    if before == p.p_exempt {
        return Ok(json!(before));
    }
    if before != p.p_expected {
        return Err(STALE);
    }
    let kind = match p.p_kind {
        Kind::Lecturer => "lecturer",
        Kind::Organisation => "organisation",
    };
    let changed = takeover_dao::change(db, p.p_kind, &key, p.p_exempt).await?;
    if changed != 1 {
        return Err(STALE);
    }
    audit(
        db,
        &key,
        "assignment.takeover_exemption_changed",
        json!({"kind":kind,"exempt":p.p_exempt}),
    )
    .await?;
    Ok(json!(p.p_exempt))
}
pub(super) async fn protect_admin(db: &mut PgConnection) -> Result<()> {
    if !crate::invoice_repository::projection_dao::other_active_admin()
        .scalar_optional::<bool>(db)
        .await?
        .unwrap_or(false)
    {
        return Err(DENIED);
    }
    Ok(())
}
pub(super) async fn activate(db: &mut PgConnection, p: Activation) -> Result<Value> {
    let user = id(&p.p_user_id)?;
    let a = actor(db, Some(&user), true, true).await?;
    if !flag(&a, "users")? || !flag(&a, "roles")? || text(&a, "id")? == user {
        return Err(DENIED);
    }
    let previous = crate::invoice_repository::projection_dao::activation_profile()
        .scalar_optional::<bool>(&mut *db)
        .await?
        .ok_or(DENIED)?;
    profile::load(db, &a, false, false).await?;
    if previous == p.p_active {
        return Ok(Value::Null);
    }
    if previous && operations_dao::privileged(db).await? {
        protect_admin(db).await?
    }
    if !catalogue_activity_dao::activate(db, &user, p.p_active).await? {
        return Err(DENIED);
    }
    audit(
        db,
        &user,
        if p.p_active {
            "user.activated"
        } else {
            "user.deactivated"
        },
        json!({"previous_active":previous,"active":p.p_active}),
    )
    .await?;
    Ok(Value::Null)
}
