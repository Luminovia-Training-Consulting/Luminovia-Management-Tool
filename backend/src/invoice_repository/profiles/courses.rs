use super::super::period::utc;
use super::*;
use jiff::Timestamp;
use std::collections::{BTreeMap, BTreeSet};
struct Run {
    title: String,
    zone: String,
    template: String,
    start: Timestamp,
    end: Timestamp,
    open: bool,
}

pub(super) async fn list(db: &mut PgConnection, q: Person) -> Result<Value> {
    select_person(db, q).await?;
    let mut runs = BTreeMap::new();
    let now: String = sqlx::query_scalar("select now()::text")
        .fetch_one(&mut *db)
        .await?;
    let now = stamp(&now)?;
    let rows = sqlx::query(
        "select id::text,template_id::text,title,time_zone,starts_at::text,ends_at::text,can_open
         from private.profiles_courses limit $1",
    )
    .bind(LIMIT)
    .fetch_all(&mut *db)
    .await?;
    for row in bounded(rows)? {
        let id: String = row.try_get("id")?;
        let start = stamp(row.try_get("starts_at")?)?;
        let end = stamp(row.try_get("ends_at")?)?;
        let entry = runs.entry(id).or_insert(Run {
            title: row.try_get("title")?,
            zone: row.try_get("time_zone")?,
            template: row.try_get("template_id")?,
            start,
            end,
            open: row.try_get("can_open")?,
        });
        entry.start = entry.start.min(start);
        entry.end = entry.end.max(end);
    }
    let mut topics = BTreeMap::<String, BTreeSet<String>>::new();
    if !runs.is_empty() {
        for (template, topic) in bounded(
            sqlx::query_as::<_, (String, String)>(
                "select template_id::text,id::text from private.profiles_course_topics limit $1",
            )
            .bind(LIMIT)
            .fetch_all(db)
            .await?,
        )? {
            topics.entry(template).or_default().insert(topic);
        }
    }
    let mut runs: Vec<_> = runs.into_iter().collect();
    runs.sort_by_key(|(_, r)| std::cmp::Reverse(r.start));
    let empty = BTreeSet::new();
    let mut result = Vec::with_capacity(runs.len());
    for (id, r) in runs {
        let state = if r.end <= now {
            "past"
        } else if r.start > now {
            "upcoming"
        } else {
            "current"
        };
        result.push(json!({
            "course_run_id":id, "title":r.title, "time_zone":r.zone,
            "starts_at":utc(r.start), "ends_at":utc(r.end),
            "state":state, "can_open":r.open,
            "topic_ids":topics.get(&r.template).unwrap_or(&empty)
        }));
    }
    Ok(Value::Array(result))
}
