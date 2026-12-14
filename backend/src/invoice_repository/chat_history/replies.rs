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
    let versions=sqlx::query_as::<_,(String,i32)>("select id::text,content_version from private.history_messages where id=any($1::text[]::uuid[])").bind(&keys).fetch_all(&mut *db).await?.into_iter().collect::<BTreeMap<_,_>>();
    for (key, version) in keys.iter().zip(p.p_versions) {
        if versions.get(key) != Some(&version) {
            return Err(ReadError::Conflict);
        }
    }
    parents(db, &keys).await
}
pub(super) async fn parents(db: &mut PgConnection, keys: &[String]) -> Result<Value> {
    let rows = sqlx::query(
        "select child_id::text,id::text,room_id::text,sender_name,ciphertext
         from private.history_parents where child_id=any($1::text[]::uuid[])",
    )
    .bind(keys)
    .fetch_all(&mut *db)
    .await?;
    let rows = projection::reveal(db, rows, projection::parent).await?;
    let mut result = json!({});
    for parent in rows {
        // Omit children without an edge. A removed parent keeps the edge
        // visible as a null preview, with no remaining name, text or ID.
        let child = text(&parent["child_id"])?;
        result[child] = if parent["id"].is_null() {
            Value::Null
        } else {
            let excerpt = text(&parent["body"])?.chars().take(200).collect::<String>();
            json!({"id":parent["id"],"sender_name":parent["sender_name"],"body":excerpt})
        };
    }
    Ok(result)
}
