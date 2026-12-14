//! Scoped course writes. The actor creating a lecturer room can differ from
//! the lecturer being assigned. Published resources retain their first owner.
use super::ReadError;
use sqlx::PgConnection;

/// For a new room only, give the current active staff actor first ownership.
/// The existing membership path assigns the lecturer only if no owner exists.
/// The insert view independently enforces the same actor and offer.
pub(super) async fn create_room(db: &mut PgConnection, job: &str) -> Result<String, ReadError> {
    let (actor, active, roles): (String, bool, Vec<String>) = sqlx::query_as(
        "select actor::text,active,roles from private.course_room_creator where offer=$1::text::uuid",
    )
    .bind(job)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ReadError::Denied)?;
    let staff = active
        && roles.iter().any(|role| {
            matches!(
                role.as_str(),
                "admin" | "owner" | "management" | "senior_lecturer" | "lecturer"
            )
        });
    Ok(sqlx::query_scalar(
        "insert into private.course_room_insert(job_id,owner_id) values($1::text::uuid,$2::text::uuid) returning id::text",
    )
    .bind(job)
    .bind(staff.then_some(actor))
    .fetch_one(db)
    .await?)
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
    sqlx::query(
        "select set_config('luminovia.course_share_checked','',true),
         set_config('luminovia.course_share_run',$1,true),
         set_config('luminovia.course_share_version',$2,true)",
    )
    .bind(run)
    .bind(version)
    .execute(&mut *db)
    .await?;
    sqlx::query(
        "select set_config('luminovia.course_share_checked','rust-v1',true)
         from private.course_share_source where version_id=$1::text::uuid and run_id=$2::text::uuid",
    )
    .bind(version)
    .bind(run)
    .fetch_optional(db)
    .await?
    .ok_or(ReadError::Denied)?;
    Ok(())
}

/// Clear the permit before subsequent effects and before the next batch item.
/// A failed command aborts the transaction and discards its local settings.
pub(super) async fn shared(db: &mut PgConnection) -> Result<(), ReadError> {
    sqlx::query(
        "select set_config('luminovia.course_share_checked','',true),
         set_config('luminovia.course_share_run','',true),
         set_config('luminovia.course_share_version','',true)",
    )
    .execute(db)
    .await?;
    Ok(())
}
