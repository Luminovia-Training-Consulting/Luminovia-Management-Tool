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
    crate::invoice_repository::row_dao::removal_dependent_target(id)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let jobs = checked(
        crate::invoice_repository::projection_dao::removal_dependent_jobs()
            .scalar_all::<String>(&mut *db)
            .await?,
    )?;
    // The mapping is admissible only while the matching claim still exists.
    // Bind all statuses, including historical cancelled allocations.
    if !jobs.is_empty() {
        let saved = dao::capture(db, &op.result.operation_id, &jobs).await?;
        if saved.rows_affected() != jobs.len() as u64 {
            return Err(CHANGED);
        }
    }
    let rooms = checked(
        crate::invoice_repository::projection_dao::removal_dependent_rooms()
            .scalar_all::<String>(&mut *db)
            .await?,
    )?;
    let (owned_room_count, owned_room_hash) = snapshot::owned_rooms(db, id).await?;
    if expected["counts"]["released_chat_ownership"].as_u64() != Some(rooms.len() as u64)
        || owned_room_count != rooms.len()
        || expected["hashes"]["released_chat_ownership"] != owned_room_hash
    {
        return Err(CHANGED);
    }
    if !rooms.is_empty() {
        let eligible = checked(
            crate::invoice_repository::projection_dao::removal_dependent_staff()
                .record_all::<(String, String)>(&mut *db)
                .await?,
        )?;
        let mut next = BTreeMap::new();
        for (room, user) in eligible {
            next.entry(room).or_insert(user);
        }
        let owners = rooms.iter().map(|key| next.remove(key)).collect::<Vec<_>>();
        let changed = dao::successors(db, &rooms, owners, id).await?;
        if changed.rows_affected() != rooms.len() as u64 {
            return Err(CHANGED);
        }
    }
    if dao::rooms_remain(db, id).await? {
        return Err(CHANGED);
    }
    Ok(Some(Dependents { jobs }))
}

impl Dependents {
    pub(super) async fn reconcile(self, db: &mut PgConnection, op: &Operation) -> Result<()> {
        if self.jobs.is_empty() {
            return Ok(());
        }
        let current = checked(dao::jobs(db, &self.jobs).await?)?;
        if !current.iter().map(|(id, _, _)| id).eq(self.jobs.iter()) {
            return Err(CHANGED);
        }
        let mut confirmed = BTreeMap::new();
        for job in checked(dao::confirmed(db, &self.jobs).await?)? {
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
        let released = crate::invoice_repository::mutation_dao::delete_removal_dependent_release(
            db,
            &op.result.operation_id,
        )
        .await?;
        if released.rows_affected() != self.jobs.len() as u64 {
            return Err(CHANGED);
        }
        Ok(())
    }
}
