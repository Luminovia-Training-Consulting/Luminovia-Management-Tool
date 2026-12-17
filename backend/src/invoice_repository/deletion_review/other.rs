//! Account and document reviews on the isolated deletion connection.
//! Only a reviewed account may be deactivated. Neither branch removes rows.
use super::*;
use authority::Actor;
mod dao;
pub(super) async fn organisation_exclusions(db: &mut PgConnection) -> Result<Vec<String>> {
    dao::immutable(db, true).await
}
mod ownership;

use crate::invoice_repository::role_authority::rank;
async fn ranks(db: &mut PgConnection, target: &str) -> Result<(i32, i32)> {
    let rows = dao::roles(db, target).await?;
    let mut actor = 0;
    let mut subject = 0;
    for (own, role) in rows {
        let level = i32::from(rank(&role));
        if level == 0 {
            return Err(DENIED);
        }
        if own {
            actor = actor.max(level)
        } else {
            subject = subject.max(level)
        }
    }
    Ok((actor, subject))
}
pub(super) async fn authorize(
    db: &mut PgConnection,
    a: &mut Actor,
    kind: &str,
    id: &str,
) -> Result<bool> {
    local_context!(&mut *db,
        "deletion_review_target" => id,
        "deletion_review_kind" => kind,
    )
    .await?;
    if kind == "account" {
        if !a.has("users.roles.manage") {
            return Ok(false);
        }
        let Some(label) =
            crate::invoice_repository::projection_dao::deletion_account_target_for_id(id)
                .scalar_optional(&mut *db)
                .await?
        else {
            return Ok(false);
        };
        let (actor, target) = ranks(db, id).await?;
        if actor != 3 && actor <= target {
            return Ok(false);
        }
        a.label = Some(label);
        a.mode = "admin";
        return Ok(true);
    }
    let Some(own) = crate::invoice_repository::projection_dao::deletion_document_target_for_id(id)
        .scalar_optional::<bool>(db)
        .await?
    else {
        return Ok(false);
    };
    if !own && !(a.admin && a.has("jobs.manage")) {
        return Ok(false);
    }
    a.mode = if a.admin { "admin" } else { "owner" };
    Ok(true)
}
pub(super) async fn replay(
    db: &mut PgConnection,
    a: &Actor,
    row: &sqlx::postgres::PgRow,
) -> Result<()> {
    let mode: &str = row.try_get("authority")?;
    let id: &str = row.try_get("target_id")?;
    if row.try_get::<&str, _>("kind")? == "account" {
        if mode != "admin" || !a.has("users.roles.manage") {
            return Err(DENIED);
        }
        let target = dao::prior_rank(db, row.try_get("id")?)
            .await?
            .ok_or(DENIED)?;
        let (actor, current) = ranks(db, id).await?;
        if actor != 3 && actor <= target.max(current) {
            return Err(DENIED);
        }
    } else if !(mode == "owner" || mode == "admin" && a.admin) {
        return Err(DENIED);
    }
    Ok(())
}
pub(super) async fn deactivate(db: &mut PgConnection, id: &str, plan: &str) -> Result<i32> {
    let (actor, target) = ranks(db, id).await?;
    if actor != 3 && actor <= target {
        return Err(DENIED);
    }
    local_context!(&mut *db, "deletion_review_plan" => plan).await?;
    let changed =
        crate::invoice_repository::mutation_dao::update_deletion_account_fence(db, id).await?;
    if changed.rows_affected() != 1 {
        return Err(CHANGED);
    }
    Ok(target)
}
pub(super) async fn document(db: &mut PgConnection, s: &mut Scope, id: &str) -> Result<()> {
    // Match only the owner's retired uses. Acknowledgements and dedicated
    // support, accounting or intake evidence remain blocking references.
    if dao::retired_owner(db, id).await?.is_some() {
        s.add("private.course_resources", dao::retired_resources());
    }
    s.academic();
    s.receipts();
    Ok(())
}
pub(super) async fn account(db: &mut PgConnection, c: &Catalog, id: &str) -> Result<Scope> {
    ownership::build(db, c, id).await
}
pub(super) async fn extend(db: &mut PgConnection, id: &str, value: &mut Value) -> Result<()> {
    let (audit_count, audit_hash) = snapshot::audit(db).await?;
    value["counts"]["audit_attributions"] = json!(audit_count);
    value["hashes"]["audit_attributions"] = json!(audit_hash);
    let (room_count, room_hash) = snapshot::owned_rooms(db, id).await?;
    value["counts"]["released_chat_ownership"] = json!(room_count);
    value["hashes"]["released_chat_ownership"] = json!(room_hash);
    let blockers = value["blockers"].as_array_mut().ok_or(INVALID)?;
    // Room ownership is released by the accounts worker. No room is added
    // to this scope and the reviewed room digests are rechecked on confirm.
    // snapshot::review_other already excluded just the ownership FK.
    let pending = dao::pending(db, id).await?;
    if pending > 0 {
        blockers
            .push(json!({"code":"referenced","kind":"pending_personal_deletions","count":pending}));
    }
    if value.to_string().len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    Ok(())
}
