//! Upload eligibility. The database independently restricts visibility and
//! checks the actor and target again on each write.
use super::{
    BAD, DENIED, Result,
    allocation::{Actor, Input},
};
use crate::invoice_repository::role_authority::rank;
use sqlx::{PgConnection, Row};

pub(super) async fn require(db: &mut PgConnection, input: &Input<'_>, actor: &Actor) -> Result<()> {
    let owner = input.owner.unwrap_or(&actor.id);
    let delegated = owner != actor.id;
    if input.kind == "invoice" {
        // Lock both active profiles in stable order before evaluating rights.
        let profiles: Vec<String> = sqlx::query_scalar(
            "select id::text from private.reservation_invoice_profiles order by id for share",
        )
        .fetch_all(&mut *db)
        .await?;
        if !profiles.contains(&actor.id) || !profiles.iter().any(|p| p == owner) {
            return Err(DENIED);
        }
    }
    // Only a replacement can be a previously uploaded course message.
    if input.replace.is_some()
        && sqlx::query("select 1 from private.reservation_course_message_replacement")
            .fetch_optional(&mut *db)
            .await?
            .is_some()
    {
        return Err(BAD);
    }
    let access = sqlx::query(
        "select id::text,owner_id::text,users,verify,roles,finance,contracts,jobs
        from private.reservation_scope",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if access.try_get::<&str, _>("id")? != actor.id
        || access.try_get::<&str, _>("owner_id")? != owner
        || (matches!(input.scope, "job_before" | "job_after")
            && !access.try_get::<bool, _>("jobs")?)
    {
        return Err(DENIED);
    }
    if delegated {
        let permitted = match input.kind {
            "contract" => access.try_get("contracts")?,
            "cv" => access.try_get("users")?,
            "invoice" => access.try_get("finance")?,
            "certificate" => {
                access.try_get::<bool, _>("users")?
                    && access.try_get::<bool, _>("verify")?
                    && access.try_get::<bool, _>("roles")?
            }
            _ => false,
        };
        if !permitted || input.scope != "personal" {
            return Err(DENIED);
        }
    }
    if input.kind == "invoice" || (delegated && input.kind == "certificate") {
        let rows: Vec<(String, String)> =
            sqlx::query_as("select user_id::text,role::text from private.reservation_upload_roles")
                .fetch_all(db)
                .await?;
        let mut teacher = false;
        let (mut authority, mut subject) = (0, 0);
        for (id, role) in rows {
            if id == owner {
                teacher |= matches!(role.as_str(), "lecturer" | "senior_lecturer");
                subject = subject.max(rank(&role));
            } else if id == actor.id {
                authority = authority.max(rank(&role));
            } else {
                return Err(DENIED);
            }
        }
        if !teacher || (input.kind == "certificate" && authority != 3 && authority <= subject) {
            return Err(DENIED);
        }
    }
    Ok(())
}
