use super::*;
pub(super) async fn bootstrap(
    db: &mut PgConnection,
    t: &Terms,
    id: &str,
    handover: Option<&str>,
) -> Result<()> {
    require(
        id.parse::<luminovia_backend::identifiers::UserId>()?
            .to_string()
            == id,
    )?;
    licence::stored_active(db, t).await?;
    luminovia_backend::invoice_repository::advance_installation_seat_revision(db)
        .await
        .map_err(|_| "seat_revision")?;
    session_dao::lock_users(db).await?;
    let previous = profile_dao::administrator(db, t).await?;
    if let Some(input) = handover {
        first_profile::provision(db, t, id, input, previous.is_some()).await?;
    }
    if let Some(previous) = previous {
        require(previous == id)?;
        return profile_dao::active_admin(db, id).await;
    }
    require(!profile_dao::role_conflict(db, id).await?)?;
    // Keep the activation decision local without sending the address to
    // the operator process. The table locks above also cover GoTrue changes.
    let account = profile_dao::account(db, id).await?;
    require(
        account.try_get::<bool, _>("active")?
            && account.try_get::<Option<&str>, _>("confirmed")?.is_some()
            && account.try_get::<Option<bool>, _>("has_address")? == Some(true),
    )?;
    let used =
        luminovia_backend::invoice_repository::installation_occupancy(db, &t.installation_id)
            .await
            .map_err(|_| "capacity")?;
    require(used < t.limits.seat_count)?;
    let mode = profile_dao::policy(db).await?;
    if mode == "required" {
        profile_dao::verified_factor(db, id).await?;
    } else {
        require(matches!(mode.as_str(), "disabled" | "enrolment"))?;
    }
    licence::stored_active(db, t).await?;
    profile_dao::install_admin(db, t, id).await
}
