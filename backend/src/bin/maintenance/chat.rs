use super::{PgConnection, Result, Timestamp, cutoff, refused};
use luminovia_backend::chat_retention::Retention;
use sqlx::{Connection, Row};

pub(super) async fn run(db: &mut PgConnection, now: Timestamp) -> Result<Option<u64>> {
    let locked: bool = sqlx::query_scalar(
        "select pg_try_advisory_xact_lock(hashtextextended('chat-retention',0))",
    )
    .fetch_one(&mut *db)
    .await?;
    if !locked {
        return Ok(None);
    }
    let defaults = sqlx::query_scalar::<_, i32>("select hours from maintenance.defaults limit 2")
        .fetch_all(&mut *db)
        .await?;
    let [default] = defaults.as_slice() else {
        return Err(refused());
    };
    let mut cursor: Option<(String, String)> = None;
    let mut removed = 0_u64;
    let before = cutoff(now, 8)?;
    while removed < 250 {
        let limit = 250 - removed;
        let batch = sqlx::query(
            "select m.id::text,m.created_at::text,r.retention_hours
            from maintenance.messages m join maintenance.rooms r on r.id=m.room_id
            where m.created_at<=$1::text::timestamptz
            and ($2::text is null or (m.created_at,m.id)>($2::text::timestamptz,$3::text::uuid))
            order by m.created_at,m.id limit $4 for update of m skip locked",
        )
        .bind(&before)
        .bind(cursor.as_ref().map(|(at, _)| at))
        .bind(cursor.as_ref().map(|(_, id)| id))
        .bind(limit as i64)
        .fetch_all(&mut *db)
        .await?;
        if batch.is_empty() {
            break;
        }
        let mut ids = Vec::with_capacity(batch.len());
        for row in &batch {
            let at: &str = row.try_get(1)?;
            let hours = row.try_get::<Option<i32>, _>(2)?.unwrap_or(*default);
            let created = super::timestamp(at)?;
            if !Retention::at(now, hours)
                .ok_or_else(refused)?
                .expired(created)
            {
                return Err(refused());
            }
            ids.push(row.try_get::<String, _>(0)?);
        }
        // A pending operation may fence arbitrary related records. Keep its
        // installed trigger authoritative, without granting the worker EXECUTE
        // on a function accepting arbitrary tables or exposing deletion scopes.
        removed += remove_available(db, now, &ids).await?;
        if batch.len() < limit as usize {
            break;
        }
        let last = batch.last().ok_or_else(refused)?;
        cursor = Some((last.try_get(1)?, last.try_get(0)?));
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
        let tasks=sqlx::query_as::<_,(String,i32)>("select id::text,version from maintenance.tasks t
             where source_message_id=any($1::text[]::uuid[]) and ($2::text is null or t.id>$2::text::uuid)
             order by t.id limit 250 for update").bind(ids).bind(&cursor).fetch_all(&mut *db).await?;
        if tasks.is_empty() {
            break;
        }
        let mut keys = Vec::with_capacity(tasks.len());
        let mut versions = Vec::with_capacity(tasks.len());
        for (key, version) in tasks {
            keys.push(key);
            versions.push(version.checked_add(1).ok_or_else(refused)?);
        }
        let updated = sqlx::query(
            r#"update maintenance.tasks t set source_message_id=null,
          request_payload=t.request_payload || '{"source_message_id":null}'::jsonb,
          version=v.next,updated_at=$3::text::timestamptz
          from unnest($1::text[]::uuid[],$2::integer[]) v(key,next) where t.id=v.key"#,
        )
        .bind(&keys)
        .bind(&versions)
        .bind(now.to_string())
        .execute(&mut *db)
        .await?;
        if updated.rows_affected() != keys.len() as u64 {
            return Err(refused());
        }
        if keys.len() < 250 {
            break;
        }
        cursor = keys.pop();
    }
    for sql in [
        "delete from maintenance.notifications where resource_id=any($1::text[]::uuid[])",
        "delete from maintenance.reactions where message_id=any($1::text[]::uuid[])",
        "delete from maintenance.revisions where message_id=any($1::text[]::uuid[])",
        "delete from maintenance.mentions where message=any($1::text[])",
    ] {
        sqlx::query(sql).bind(ids).execute(&mut *db).await?;
    }
    let removed = sqlx::query("delete from maintenance.messages where id=any($1::text[]::uuid[])")
        .bind(ids)
        .execute(db)
        .await?;
    if removed.rows_affected() != ids.len() as u64 {
        return Err(refused());
    }
    Ok(())
}
