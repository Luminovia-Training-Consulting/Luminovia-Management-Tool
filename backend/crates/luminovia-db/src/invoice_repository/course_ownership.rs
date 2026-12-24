//! Scoped course writes. The actor creating a lecturer room can differ from
//! the lecturer being assigned. Published resources retain their first owner.
use super::ReadError;
mod room_dao;
use sqlx::PgConnection;

/// For a new room only, give the current active staff actor first ownership.
/// The existing membership path assigns the lecturer only if no owner exists.
/// The insert view independently enforces the same actor and offer.
pub(super) async fn create_room(
    db: &mut PgConnection,
    job: &str,
) -> Result<Option<String>, ReadError> {
    let (actor, active, roles, lms_enabled): (String, bool, Vec<String>, bool) =
        crate::invoice_repository::projection_dao::course_room_creator_for_offer(job)
            .record_optional(&mut *db)
            .await?
            .ok_or(ReadError::Denied)?;
    // Chat is optional. A disabled LMS must not roll back a valid assignment.
    if !lms_enabled {
        return Ok(None);
    }
    let staff = active
        && roles.iter().any(|role| {
            matches!(
                role.as_str(),
                "admin" | "owner" | "management" | "senior_lecturer" | "lecturer"
            )
        });
    room_dao::create(db, job, staff.then_some(actor))
        .await
        .map(Some)
}

/// A manager can edit another person's share. Its original class and creator
/// must survive withdrawal and reactivation. Non-managers can only reactivate
/// their own share in the same capacity. Neither owner column is writable.
pub(super) fn retain_owner(
    stored: &str,
    capacity: &str,
    manager: bool,
    mine: bool,
) -> Result<(), ReadError> {
    if matches!(stored, "staff" | "company" | "lecturer")
        && (manager || (mine && stored == capacity))
    {
        Ok(())
    } else {
        Err(ReadError::Denied)
    }
}

/// Call after locking the authorized document FOR UPDATE. The source takes
/// FOR SHARE on its version. This statement sees registry changes committed
/// while waiting. The source reuses the complete course-file exclusion view,
/// including all versions of dedicated evidence, even if a share was withdrawn.
pub(super) async fn sharing(
    db: &mut PgConnection,
    run: &str,
    version: &str,
) -> Result<(), ReadError> {
    local_context!(&mut *db,
        "course_share_checked" => "",
        "course_share_run" => run,
        "course_share_version" => version,
    )
    .await?;
    if !super::context_dao::course_share(db, version, run).await? {
        return Err(ReadError::Denied);
    }
    Ok(())
}

/// Clear the permit before subsequent effects and before the next batch item.
/// A failed command aborts the transaction and discards its local settings.
pub(super) async fn shared(db: &mut PgConnection) -> Result<(), ReadError> {
    local_context!(db,
        "course_share_checked" => "",
        "course_share_run" => "",
        "course_share_version" => "",
    )
    .await?;
    Ok(())
}
