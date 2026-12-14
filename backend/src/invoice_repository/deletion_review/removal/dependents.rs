//! An account owns its memberships and claims, never the rooms or jobs.
//! Preserve the previous job and room lock order throughout the DB phase.
use super::*;

pub(super) struct Dependents {
    jobs: Vec<String>,
}

pub(super) async fn capture(db: &mut PgConnection, op: &Operation) -> Result<Option<Dependents>> {
    if op.result.kind != "account" {
        return Ok(None);
    }
    let id = &op.result.id;
    let expected = op.expected.as_ref().ok_or(CHANGED)?;
    sqlx::query(
        "select target_id from private.removal_dependent_target where target_id=$1::text::uuid",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let jobs=checked(sqlx::query_scalar::<_,String>(
        "select id::text from private.removal_dependent_jobs order by id limit 50001 for update")
        .fetch_all(&mut *db).await?)?;
    // The mapping is admissible only while the matching claim still exists.
    // Bind all statuses, including historical cancelled allocations.
    if !jobs.is_empty() {
        let saved = sqlx::query(
            "insert into private.removal_dependent_capture(operation_id,job_id)
              select $1::text::uuid,unnest($2::text[]::uuid[])",
        )
        .bind(&op.result.operation_id)
        .bind(&jobs)
        .execute(&mut *db)
        .await?;
        if saved.rows_affected() != jobs.len() as u64 {
            return Err(CHANGED);
        }
    }
    let rooms=checked(sqlx::query_scalar::<_,String>(
        "select id::text from private.removal_dependent_rooms order by id limit 50001 for update")
        .fetch_all(&mut *db).await?)?;
    let hashes = snapshot::owned_rooms(db, id).await?;
    if expected["counts"]["released_chat_ownership"].as_u64() != Some(rooms.len() as u64)
        || hashes.len() != rooms.len()
        || expected["hashes"]["released_chat_ownership"]
            != snapshot::digest(hashes.concat().as_bytes())
    {
        return Err(CHANGED);
    }
    if !rooms.is_empty() {
        let eligible = checked(
            sqlx::query_as::<_, (String, String)>(
                "select room_id::text,user_id::text from private.removal_dependent_staff
             order by room_id,user_id limit 50001",
            )
            .fetch_all(&mut *db)
            .await?,
        )?;
        let mut next = BTreeMap::new();
        for (room, user) in eligible {
            next.entry(room).or_insert(user);
        }
        let owners = rooms.iter().map(|key| next.remove(key)).collect::<Vec<_>>();
        let changed = sqlx::query(
            "update private.removal_dependent_owners r set owner_id=v.successor
            from unnest($1::text[]::uuid[],$2::text[]::uuid[]) v(room,successor)
            where r.id=v.room and r.owner_id=$3::text::uuid",
        )
        .bind(&rooms)
        .bind(owners)
        .bind(id)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() != rooms.len() as u64 {
            return Err(CHANGED);
        }
    }
    if sqlx::query("select id from public.chat_rooms where owner_id=$1::text::uuid limit 1")
        .bind(id)
        .fetch_optional(db)
        .await?
        .is_some()
    {
        return Err(CHANGED);
    }
    Ok(Some(Dependents { jobs }))
}

impl Dependents {
    pub(super) async fn reconcile(self, db: &mut PgConnection, op: &Operation) -> Result<()> {
        if self.jobs.is_empty() {
            return Ok(());
        }
        let current = checked(
            sqlx::query_as::<_, (String, String, i32)>(
                "select j.id::text,j.status,j.capacity from public.jobs j
             where j.id=any($1::text[]::uuid[]) order by j.id limit 50001",
            )
            .bind(&self.jobs)
            .fetch_all(&mut *db)
            .await?,
        )?;
        if !current.iter().map(|(id, _, _)| id).eq(self.jobs.iter()) {
            return Err(CHANGED);
        }
        let mut confirmed = BTreeMap::new();
        for job in checked(
            sqlx::query_scalar::<_, String>(
                "select job_id::text from public.job_claims where job_id=any($1::text[]::uuid[])
             and status='confirmed' limit 50001",
            )
            .bind(&self.jobs)
            .fetch_all(&mut *db)
            .await?,
        )? {
            *confirmed.entry(job).or_insert(0_i32) += 1;
        }
        let mut published = Vec::new();
        let mut filled = Vec::new();
        for (id, status, capacity) in current {
            if !matches!(status.as_str(), "published" | "filled") {
                continue;
            }
            if capacity <= 0 {
                return Err(INVALID);
            }
            let remaining = confirmed.get(&id).copied().unwrap_or_default();
            let positions = if capacity > 1 { remaining.max(1) } else { 1 };
            if remaining >= capacity {
                filled.push((id, positions));
            } else {
                // Even when the last confirmed teacher leaves, an account
                // deletion keeps a published offer open.
                published.push((id, positions));
            }
        }
        for (status, ids) in [("published", published), ("filled", filled)] {
            if ids.is_empty() {
                continue;
            }
            let (ids, positions): (Vec<_>, Vec<_>) = ids.into_iter().unzip();
            let changed = sqlx::query(crate::invoice_repository::single_capacity::DEPENDENTS)
                .bind(status)
                .bind(&ids)
                .bind(positions)
                .execute(&mut *db)
                .await?;
            if changed.rows_affected() != ids.len() as u64 {
                return Err(CHANGED);
            }
        }
        let released = sqlx::query(
            "delete from private.removal_dependent_release where operation_id=$1::text::uuid",
        )
        .bind(&op.result.operation_id)
        .execute(db)
        .await?;
        if released.rows_affected() != self.jobs.len() as u64 {
            return Err(CHANGED);
        }
        Ok(())
    }
}
