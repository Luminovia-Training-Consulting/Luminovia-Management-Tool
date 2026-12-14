//! Load the visible series as a set. Receipt order (not database row order)
//! and stable per-run session order are part of the public revision.
use super::*;
use std::collections::BTreeMap;

struct Run {
    editable: bool,
    class: Option<String>,
    delivery: (String, String, Option<Value>),
    keys: Vec<String>,
    sessions: Vec<Value>,
}

pub(super) async fn runs(
    db: &mut PgConnection,
    ids: Vec<String>,
    org: &str,
    zone: &str,
    patterns: &Value,
    active: bool,
    manager: bool,
) -> Result<Vec<Value>> {
    let details = bounded(sqlx::query(
        "select id::text,published,archived,allocated,enrolled,owned,class_id::text,
         delivery_type,venue,defaults::text from private.calendar_details
         where id=any($1::text[]::uuid[]) and organisation_id=$2::text::uuid and time_zone=$3 limit $4"
    ).bind(&ids).bind(org).bind(zone).bind(LIMIT).fetch_all(&mut *db).await?)?;
    let mut runs = BTreeMap::new();
    for row in details {
        let key: String = row.try_get("id")?;
        let run = Run {
            editable: active
                && !row.try_get::<bool, _>("published")?
                && !row.try_get::<bool, _>("archived")?
                && !row.try_get::<bool, _>("allocated")?
                && !row.try_get::<bool, _>("enrolled")?
                && (manager || row.try_get::<bool, _>("owned")?),
            class: row.try_get("class_id")?,
            delivery: (
                row.try_get("delivery_type")?,
                row.try_get("venue")?,
                row.try_get::<Option<String>, _>("defaults")?
                    .map(decode)
                    .transpose()?,
            ),
            keys: Vec::new(),
            sessions: Vec::new(),
        };
        if runs.insert(key, run).is_some() {
            return Err(CONFLICT);
        }
    }
    // Refuse the whole series before reading history if any receipt key is
    // outside the caller's organisation, time zone or visibility.
    if runs.len() != ids.len() || ids.iter().any(|id| !runs.contains_key(id)) {
        return Err(DENIED);
    }
    let mut history = sqlx::query(
        "select course_run_id::text,id::text,starts_at::text,ends_at::text,linked
         from private.calendar_history h where course_run_id=any($1::text[]::uuid[])
         order by h.course_run_id,h.starts_at,h.ends_at,h.id",
    )
    .bind(&ids)
    .fetch(db);
    let now = Timestamp::now();
    while let Some(row) = std::future::poll_fn(|cx| history.as_mut().poll_next(cx)).await {
        let row = row?;
        let run = runs
            .get_mut(row.try_get::<&str, _>("course_run_id")?)
            .ok_or(DENIED)?;
        if run.sessions.len() == MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let starts: &str = row.try_get("starts_at")?;
        run.editable &= stamp(starts)? > now && !row.try_get::<bool, _>("linked")?;
        run.keys.push(row.try_get("id")?);
        run.sessions.push(
            json!({"starts_at":instant(starts)?,"ends_at":instant(row.try_get("ends_at")?)?}),
        );
    }
    drop(history);
    ids.into_iter()
        .map(|id| {
            let run = runs.remove(&id).ok_or(DENIED)?;
            let scheduled = !run.keys.is_empty();
            Ok(json!({
                "id":id,
                "pattern":patterns[&id],
                "sessions":run.sessions,
                "editable":run.editable && scheduled,
                "class":run.class,
                "delivery":run.delivery,
                "session_ids":scheduled.then_some(run.keys),
            }))
        })
        .collect()
}
