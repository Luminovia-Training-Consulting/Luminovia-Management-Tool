//! Offline first-install handover for an explicitly reviewed Auth identity.
//! This runs inside the signed Academy bootstrap transaction after the
//! installation, seat revision and Auth/profile/role tables have been locked.
//! No web route, role, user metadata or profile reactivation is involved.
use super::*;

#[path = "../../profile_reference.rs"]
mod reference;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Handover {
    installation_id: String,
    release_commit: String,
    auth_id: String,
    email: String,
    created_at: String,
}

pub(super) async fn provision(
    db: &mut PgConnection,
    terms: &Terms,
    id: &str,
    raw: &str,
    completed: bool,
) -> Result<()> {
    require(raw.len() <= 2048 && raw.trim_start().starts_with('{'))?;
    let handover: Handover = serde_json::from_str(raw)?;
    require(
        handover.installation_id == terms.installation_id
            && handover.release_commit == terms.release_commit
            && handover.auth_id == id
            && handover.email.contains('@')
            && handover.email.len() <= 254
            && handover.email.is_ascii()
            && handover.email.bytes().all(|b| b.is_ascii_graphic()),
    )?;
    let created = contract::parse_rfc3339(&handover.created_at).ok_or("time")?;
    // Only GoTrue-owned columns. Never read passwords, factors or user metadata.
    let row = profile_dao::handover(db, terms, id).await?;
    let pinned = licence::instant(row.try_get("pinned_at")?)?;
    let confirmed = licence::instant(row.try_get("email_confirmed_at")?)?;
    let now = licence::now()?;
    require(
        row.try_get::<&str, _>("email")?
            .eq_ignore_ascii_case(&handover.email)
            && created == licence::instant(row.try_get("created_at")?)?
            && created >= pinned
            && confirmed >= pinned
            && created <= now
            && confirmed <= now
            && row.try_get::<&str, _>("role")? == "authenticated"
            && row.try_get::<&str, _>("aud")? == "authenticated"
            && !row.try_get::<bool, _>("is_sso_user")?
            && !row.try_get::<bool, _>("is_anonymous")?
            && row.try_get::<Option<&str>, _>("deleted_at")?.is_none()
            && row.try_get::<Option<&str>, _>("banned_until")?.is_none(),
    )?;
    // A replay only validates the original evidence. The caller must still
    // match the immutable receipt, active profile and actual admin role.
    if completed {
        return Ok(());
    }

    require(row.try_get::<Option<&str>, _>("last_sign_in_at")?.is_none())?;
    require(!profile_dao::handover_conflict(db, id).await?)?;
    // An existing profile (including a disabled one) is never replaced.
    // If synchronous provision already succeeded, resume ordinary admission.
    if profile_dao::existing(db, id).await? {
        return Ok(());
    }
    require(!profile_dao::defaults_exist(db).await?)?;
    let reference = reference::generate().map_err(|_| "profile_reference_unavailable")?;

    // Only this newly inserted profile can receive defaults. An old
    // installation may already have populated them during the insert.
    let zone = profile_dao::create(db, id, &reference).await?;
    let preferences = profile_dao::preferences(db, id).await?;
    if preferences
        .try_get::<Option<&str>, _>("delivery")?
        .is_none()
    {
        profile_dao::delivery(db, id, zone).await?;
    }
    if preferences.try_get::<Option<&str>, _>("inbox")?.is_none() {
        profile_dao::inbox(db, id).await?;
    }
    profile_dao::verify(db, id, &reference).await
}
