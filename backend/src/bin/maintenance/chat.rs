mod dao;
use super::{PgConnection, Result, Timestamp, cutoff, refused};
use luminovia_backend::chat_retention::Retention;
use sqlx::Connection;

pub(super) async fn run(db: &mut PgConnection, now: Timestamp) -> Result<Option<u64>> {
    let locked = dao::locked(db).await?;
    if !locked {
        return Ok(None);
    }
    let defaults = dao::defaults(db).await?;
    let [default] = defaults.as_slice() else {
        return Err(refused());
    };
    let mut cursor: Option<(String, String)> = None;
    let mut removed = 0_u64;
    let before = cutoff(now, 8)?;
    while removed < 250 {
        let limit = 250 - removed;
        let batch = dao::messages(db, &before, cursor.as_ref(), limit).await?;
        if batch.is_empty() {
            break;
        }
        let mut ids = Vec::with_capacity(batch.len());
        for (id, at, retention) in &batch {
            let hours = retention.unwrap_or(*default);
            let created = super::timestamp(at)?;
            if !Retention::at(now, hours)
                .ok_or_else(refused)?
                .expired(created)
            {
                return Err(refused());
            }
            ids.push(id.clone());
        }
        // A pending operation may fence arbitrary related records. Keep its
        // installed trigger authoritative, without granting the worker EXECUTE
        // on a function accepting arbitrary tables or exposing deletion scopes.
        removed += remove_available(db, now, &ids).await?;
        if batch.len() < limit as usize {
            break;
        }
        let last = batch.last().ok_or_else(refused)?;
        cursor = Some((last.1.clone(), last.0.clone()));
    }
    Ok(Some(removed))
}

// Split only fenced groups. Bound the number of failed bulk attempts even
// when a pending deletion covers every message in the page.
async fn remove_available(db: &mut PgConnection, now: Timestamp, ids: &[String]) -> Result<u64> {
    let mut pending = vec![ids];
    let mut failures = 0;
    let mut removed = 0;
    while let Some(group) = pending.pop() {
        if failures >= 16 {
            for id in group {
                if attempt(db, now, std::slice::from_ref(id)).await? {
                    removed += 1;
                }
            }
        } else if attempt(db, now, group).await? {
            removed += group.len() as u64;
        } else if group.len() > 1 {
            failures += 1;
            let (left, right) = group.split_at(group.len() / 2);
            pending.push(right);
            pending.push(left);
        }
    }
    Ok(removed)
}

async fn attempt(db: &mut PgConnection, now: Timestamp, ids: &[String]) -> Result<bool> {
    let mut savepoint = db.begin().await?;
    match remove(&mut savepoint, now, ids).await {
        Ok(()) => {
            savepoint.commit().await?;
            Ok(true)
        }
        Err(sqlx::Error::Database(e))
            if e.code().as_deref() == Some("55000")
                && e.message() == "Resource is being permanently deleted" =>
        {
            savepoint.rollback().await?;
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

async fn remove(db: &mut PgConnection, now: Timestamp, ids: &[String]) -> Result<()> {
    // Do not fetch task content. Change only the source field of the stored
    // request, preserving JSON numbers and independent task ownership.
    let mut cursor: Option<String> = None;
    loop {
        let tasks = dao::tasks(db, ids, cursor.as_deref()).await?;
        if tasks.is_empty() {
            break;
        }
        let mut keys = Vec::with_capacity(tasks.len());
        let mut versions = Vec::with_capacity(tasks.len());
        for (key, version) in tasks {
            keys.push(key);
            versions.push(version.checked_add(1).ok_or_else(refused)?);
        }
        let updated = dao::detach(db, &keys, versions, now).await?;
        if updated != keys.len() as u64 {
            return Err(refused());
        }
        if keys.len() < 250 {
            break;
        }
        cursor = keys.pop();
    }
    let removed = dao::purge(db, ids).await?;
    if removed != ids.len() as u64 {
        return Err(refused());
    }
    Ok(())
}
