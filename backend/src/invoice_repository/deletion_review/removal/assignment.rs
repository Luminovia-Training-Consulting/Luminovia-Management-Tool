//! Reconcile only the retained job and its lecturer rooms. The generic queue
//! still owns the claim, its sessions and every reviewed dependent row.
use super::*;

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
    let row = sqlx::query(
        "select id::text,status,capacity from private.removal_assignment_job for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(CHANGED)?;
    let job: String = row.try_get(0)?;
    let status: String = row.try_get(1)?;
    let capacity = usize::try_from(row.try_get::<i32, _>(2)?).map_err(|_| INVALID)?;
    if capacity == 0 {
        return Err(INVALID);
    }
    let lecturer=sqlx::query_scalar::<_,String>("select lecturer_id::text from public.job_claims where id=$1::text::uuid and job_id=$2::text::uuid")
        .bind(&op.result.id).bind(&job).fetch_optional(&mut *db).await?.ok_or(CHANGED)?;
    one(sqlx::query(
        "insert into private.removal_assignment_capture(operation_id,job_id,lecturer_id)
         values($1::text::uuid,$2::text::uuid,$3::text::uuid)",
    )
    .bind(&op.result.operation_id)
    .bind(&job)
    .bind(&lecturer)
    .execute(db)
    .await?)?;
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
        let rooms=checked(sqlx::query_as::<_,(String,Option<String>)>(
            "select id::text,owner_id::text from private.removal_assignment_rooms order by id limit 50001 for update")
            .fetch_all(&mut *db).await?)?;
        let remaining=checked(sqlx::query_scalar::<_,String>(
            "select lecturer_id::text from public.job_claims where job_id=$1::text::uuid and status='confirmed' order by created_at,id limit 50001")
            .bind(&self.job).fetch_all(&mut *db).await?)?;
        if !remaining.contains(&self.lecturer) {
            let removed = sqlx::query(
                "update private.removal_assignment_members set removed_at=$2::text::timestamptz
                where user_id=$1::text::uuid and removed_at is null",
            )
            .bind(&self.lecturer)
            .bind(jiff::Timestamp::now().to_string())
            .execute(&mut *db)
            .await?;
            if removed.rows_affected() > rooms.len() as u64 {
                return Err(CHANGED);
            }
            if sqlx::query("select 1 from public.chat_members m join public.chat_rooms r on r.id=m.room_id
                where r.job_id=$1::text::uuid and r.kind='lecturer_course' and m.user_id=$2::text::uuid and m.removed_at is null limit 1")
                .bind(&self.job).bind(&self.lecturer).fetch_optional(&mut *db).await?.is_some(){return Err(CHANGED);}
            for (room, owner) in rooms {
                if owner.as_ref() != Some(&self.lecturer) {
                    continue;
                }
                let next = sqlx::query_scalar::<_, String>(
                    "select lecturer_id::text from private.removal_assignment_successors
                    where room_id=$1::text::uuid order by created_at,id limit 1",
                )
                .bind(&room)
                .fetch_optional(&mut *db)
                .await?;
                one(sqlx::query(
                    "update private.removal_assignment_owners set owner_id=$1::text::uuid
                    where id=$2::text::uuid and owner_id=$3::text::uuid",
                )
                .bind(next)
                .bind(room)
                .bind(&self.lecturer)
                .execute(&mut *db)
                .await?)?;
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
        one(sqlx::query(
            "delete from private.removal_assignment_release where operation_id=$1::text::uuid",
        )
        .bind(&op.result.operation_id)
        .execute(db)
        .await?)
    }
}
