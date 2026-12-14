//! Combine only disclosed job, course, customer and contact fields. Stable
//! facet keys let one peer appear under multiple roles without duplicates.
use super::*;
use std::collections::BTreeMap;

pub(super) async fn filters(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let mut facets = BTreeMap::new();
    let contexts = sqlx::query(
        "select id::text,job_id::text,job_title,customer_name,run_id::text,
         course_title,company_id::text,company_name from private.messaging_courses limit $1",
    )
    .bind(LIMIT)
    .fetch_all(&mut *db)
    .await?;
    for row in bounded(contexts)? {
        let room: String = row.try_get("id")?;
        if let Some(key) = row
            .try_get::<Option<String>, _>("run_id")?
            .or(row.try_get("job_id")?)
        {
            let label = row
                .try_get::<Option<String>, _>("course_title")?
                .or(row.try_get("job_title")?);
            facets.insert((room.clone(), "course", key), label);
        }
        let name: Option<String> = row.try_get("customer_name")?;
        let name = name
            .as_deref()
            .map(|n| n.trim_matches(' '))
            .filter(|n| !n.is_empty());
        if let Some(key) = row
            .try_get::<Option<String>, _>("company_id")?
            .or_else(|| name.map(|n| format!("job-name:{}", n.to_lowercase())))
        {
            let label = row
                .try_get::<Option<String>, _>("company_name")?
                .or_else(|| name.map(String::from));
            facets.insert((room, "company", key), label);
        }
    }
    let companies: Vec<(String, String, String)> = sqlx::query_as(
        "select id::text,company_id::text,name from private.messaging_companies limit $1",
    )
    .bind(LIMIT)
    .fetch_all(&mut *db)
    .await?;
    for (room, key, label) in bounded(companies)? {
        facets.insert((room, "company", key), Some(label));
    }
    let peers: Vec<(String, String, String, String)> = sqlx::query_as(
        "select m.room_id::text,c.id::text,c.display_name,c.role from private.messaging_members m
         join private.messaging_contacts c on c.id=m.user_id where m.active and not m.own limit $1",
    )
    .bind(LIMIT)
    .fetch_all(db)
    .await?;
    for (room, key, label, role) in bounded(peers)? {
        if label.trim_matches(' ').is_empty() {
            continue;
        }
        let category = match role.as_str() {
            "lecturer" | "senior_lecturer" => "lecturer",
            "owner" | "admin" | "management" => "staff",
            _ => continue,
        };
        facets.insert((room, category, key), Some(label));
    }
    Ok(Value::Array(bounded(facets.into_iter().map(|((room,category,key),label)|
        json!({"room_id":room,"category":category,"facet_key":key,"label":label})).collect())?))
}
