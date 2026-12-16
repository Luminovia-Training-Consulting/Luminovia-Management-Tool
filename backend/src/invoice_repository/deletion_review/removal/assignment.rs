//! Reconcile only the retained job and its lecturer rooms. The generic queue
//! still owns the claim, its sessions and every reviewed dependent row.
use super::*;
#[path = "assignment_dao.rs"]
mod assignment_dao;
#[path = "assignment/wire_read_dao.rs"]
mod wire_read_dao;

pub(super) struct Assignment {
    job: String,
    lecturer: String,
    status: String,
    capacity: usize,
}

fn one(result: sqlx::postgres::PgQueryResult) -> Result<()> {
    if result.rows_affected() != 1 {
        return Err(CHANGED);
    }
    Ok(())
}

pub(super) async fn capture(db: &mut PgConnection, op: &Operation) -> Result<Option<Assignment>> {
    if op.result.kind != "assignment" {
        return Ok(None);
    }
    // The operation/permit fence is already set and the graph is locked.
    // Validate the retained parent before losing the only trusted link.
    let row = crate::invoice_repository::projection_dao::removal_assignment_job()
        .row_optional(&mut *db)
        .await?
        .ok_or(CHANGED)?;
    let job: String = row.try_get(0)?;
    let status: String = row.try_get(1)?;
    let capacity = usize::try_from(row.try_get::<i32, _>(2)?).map_err(|_| INVALID)?;
    if capacity == 0 {
        return Err(INVALID);
    }
    let lecturer = wire_read_dao::lecturer(db, &op.result.id, &job)
        .await?
        .ok_or(CHANGED)?;
    one(
        crate::invoice_repository::insert_dao::removal_assignment_capture(
            db,
            &op.result.operation_id,
            &job,
            &lecturer,
        )
        .await?,
    )?;
    Ok(Some(Assignment {
        job,
        lecturer,
        status,
        capacity,
    }))
}

impl Assignment {
    pub(super) async fn reconcile(self, db: &mut PgConnection, op: &Operation) -> Result<()> {
        // Lock rooms before touching their memberships, matching cancellation.
        let rooms = checked(
            crate::invoice_repository::projection_dao::removal_assignment_rooms()
                .record_all::<(String, Option<String>)>(&mut *db)
                .await?,
        )?;
        let remaining = checked(wire_read_dao::remaining(db, &self.job).await?)?;
        if !remaining.contains(&self.lecturer) {
            let removed = assignment_dao::remove_members(
                db,
                &self.lecturer,
                &jiff::Timestamp::now().to_string(),
            )
            .await?;
            if removed.rows_affected() > rooms.len() as u64 {
                return Err(CHANGED);
            }
            if assignment_dao::active_member(db, &self.job, &self.lecturer).await? {
                return Err(CHANGED);
            }
            for (room, owner) in rooms {
                if owner.as_ref() != Some(&self.lecturer) {
                    continue;
                }
                let next = assignment_dao::successor(db, &room).await?;
                one(
                    wire_read_dao::change_owner(db, next.as_deref(), &room, &self.lecturer).await?,
                )?;
            }
        }
        if self.status != "archived" {
            let status = match (remaining.len(), self.status.as_str()) {
                (0, _) => "draft",
                (n, "published" | "filled") if n >= self.capacity => "filled",
                (_, "published" | "filled") => "published",
                (_, other) => other,
            };
            one(
                sqlx::query(crate::invoice_repository::single_capacity::ASSIGNMENT)
                    .bind(status)
                    .bind(&self.job)
                    .bind(&self.status)
                    .bind(if self.capacity > 1 {
                        i32::try_from(remaining.len().max(1)).map_err(|_| INVALID)?
                    } else {
                        1
                    })
                    .execute(&mut *db)
                    .await?,
            )?;
            let details = json!({"operation_id":op.result.operation_id,"remaining_confirmed":remaining.len()});
            one(sqlx::query(crate::admin_activity::ASSIGNMENT)
                .bind(&self.job)
                .bind(details.to_string())
                .execute(&mut *db)
                .await?)?;
        }
        one(assignment_dao::clear_release(db, &op.result.operation_id).await?)
    }
}
