use super::*;
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    p_room_id: String,
    p_message_ids: Vec<String>,
    p_versions: Vec<i32>,
}
pub(super) async fn previews(db: &mut PgConnection, p: Selection) -> Result<Value> {
    scope(db, &p.p_room_id).await?;
    if p.p_message_ids.len() > 40 || p.p_message_ids.len() != p.p_versions.len() {
        return Err(BAD);
    }
    let keys = p
        .p_message_ids
        .iter()
        .map(|k| id(k))
        .collect::<Result<Vec<_>>>()?;
    if keys.is_empty() {
        return Ok(json!({}));
    }
    // Check versions and fetch visible parents from the same snapshot. A
    // missing edge and an edge whose parent was hidden are distinct results.
    let rows = sqlx::query(
        "select m.id::text message_id,m.content_version,p.child_id::text,p.id::text,
             p.room_id::text,p.sender_name,p.ciphertext
         from private.history_messages m left join private.history_parents p on p.child_id=m.id
         where m.id=any($1::text[]::uuid[])",
    )
    .bind(&keys)
    .fetch_all(db)
    .await?;
    let mut versions = BTreeMap::new();
    let mut parents = Vec::new();
    for row in rows {
        versions.insert(
            row.try_get::<String, _>("message_id")?,
            row.try_get::<i32, _>("content_version")?,
        );
        if row.try_get::<Option<&str>, _>("child_id")?.is_some() {
            parents.push(row);
        }
    }
    for (key, version) in keys.iter().zip(p.p_versions) {
        if versions.get(key) != Some(&version) {
            return Err(ReadError::Conflict);
        }
    }
    render(parents).await
}
pub(super) async fn parents(db: &mut PgConnection, keys: &[String]) -> Result<Value> {
    let rows = sqlx::query(
        "select child_id::text,id::text,room_id::text,sender_name,ciphertext
         from private.history_parents where child_id=any($1::text[]::uuid[])",
    )
    .bind(keys)
    .fetch_all(db)
    .await?;
    render(rows).await
}
async fn render(rows: Vec<sqlx::postgres::PgRow>) -> Result<Value> {
    // Multiple replies can quote the same visible message. Decrypt that
    // message once per room and only copy its bounded excerpt.
    let mut children = BTreeMap::<(String, String), Vec<String>>::new();
    let mut unique = Vec::new();
    let mut result = json!({});
    for row in rows {
        let child: String = row.try_get("child_id")?;
        let Some(id) = row.try_get::<Option<String>, _>("id")? else {
            result[child] = Value::Null;
            continue;
        };
        let siblings = children.entry((row.try_get("room_id")?, id)).or_default();
        if siblings.is_empty() {
            unique.push(row);
        }
        siblings.push(child);
    }
    let bodies = projection::reveal(unique, projection::parent).await?;
    for parent in bodies {
        let child = text(&parent["child_id"])?;
        let key = (
            text(&parent["room_id"])?.to_owned(),
            text(&parent["id"])?.to_owned(),
        );
        let excerpt = text(&parent["body"])?.chars().take(200).collect::<String>();
        let preview = json!({"id":parent["id"],"sender_name":parent["sender_name"],"body":excerpt});
        let siblings = children.remove(&key).ok_or(INVALID)?;
        for other in siblings.iter().skip(1) {
            result[other.as_str()] = preview.clone();
        }
        result[child] = preview;
    }
    Ok(result)
}
