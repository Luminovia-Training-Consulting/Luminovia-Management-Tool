use super::*;
use jiff::{SignedDuration, Timestamp};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Upload {
    p_room_id: String,
    p_archive: Value,
    p_request_id: String,
    #[serde(default)]
    p_apply: bool,
}

fn receipt(
    id: Option<&str>,
    applied: bool,
    duplicate: bool,
    count: usize,
    source: &str,
    at: &str,
) -> Value {
    json!({"archive_id":id,"applied":applied,"duplicate":duplicate,"message_count":count,"source":source,"source_exported_at":at})
}
fn field<'a>(item: &'a Value, k: &str) -> Result<&'a str> {
    item[k].as_str().ok_or(BAD)
}
fn at(s: &str) -> Result<Timestamp> {
    s.parse().map_err(|_| BAD)
}
type LegacyKey = (Timestamp, Option<Timestamp>, String, String);
fn legacy_key(item: &Value) -> Result<LegacyKey> {
    let name = field(item, "sender_name")?;
    let body = field(item, "body")?;
    if name.chars().count() > 120 || body.chars().count() > 8000 {
        return Err(BAD);
    }
    let edited = match item.get("edited_at") {
        Some(Value::Null) => None,
        Some(Value::String(s)) => Some(at(s)?),
        _ => return Err(BAD),
    };
    Ok((
        at(field(item, "created_at")?)?,
        edited,
        name.to_owned(),
        body.to_owned(),
    ))
}
async fn legacy(db: &mut PgConnection, scope: &Scope, items: &mut [Value]) -> Result<()> {
    if items.is_empty() || items.len() > 500 {
        return Err(BAD);
    }
    let mut dates = Vec::new();
    for item in items.iter() {
        if item.as_object().is_none_or(|o| o.len() != 4) {
            return Err(BAD);
        }
        dates.push(utc(legacy_key(item)?.0));
    }
    let rows=sqlx::query("select id::text,body,display_name,created_at::text,edited_at::text from private.archives_live
 where created_at=any($1::text[]::timestamptz[])").bind(&dates).fetch_all(&mut *db).await?;
    let mut matches = HashMap::<LegacyKey, Option<String>>::new();
    for row in export::messages(db, scope, rows).await? {
        matches
            .entry(legacy_key(&row)?)
            .and_modify(|v| *v = None)
            .or_insert(Some(field(&row, "id")?.to_owned()));
    }
    for item in items {
        let id = matches
            .remove(&legacy_key(item)?)
            .flatten()
            .ok_or(CONFLICT)?;
        item["id"] = json!(id);
        item["attachment"] = Value::Null;
        item["reply_to_id"] = Value::Null;
        item["reactions"] = json!([]);
    }
    Ok(())
}

async fn duplicate(
    db: &mut PgConnection,
    scope: &Scope,
    hash: &str,
    request: &str,
    apply: bool,
) -> Result<Option<Value>> {
    let mut rows=sqlx::query("select id::text,source,source_exported_at::text,request_id::text,fingerprint from private.archives_owned
 order by id").fetch_all(&mut *db).await?;
    // The owner/request pair is unique. Preserve the UUID order of all
    // earlier requests when checking the exact retry first.
    for index in 0..rows.len() {
        if rows[index].try_get::<&str, _>("request_id")? == request {
            rows[..=index].rotate_right(1);
            break;
        }
    }
    let mut expected = HashMap::new();
    for r in rows {
        let proof = text(&r, "fingerprint")?;
        let key = version(&proof)?;
        if let std::collections::hash_map::Entry::Vacant(slot) = expected.entry(key) {
            slot.insert(scope.proof(db, "save", hash, Some(key)).await?);
        }
        if expected.get(&key) != Some(&proof) {
            if text(&r, "request_id")? == request {
                return Err(CONFLICT);
            }
            continue;
        }
        let id = text(&r, "id")?;
        let count = sqlx::query(
            "select position from private.archives_entries where archive_id=$1::text::uuid",
        )
        .bind(&id)
        .fetch_all(db)
        .await?
        .len();
        return Ok(Some(receipt(
            Some(&id),
            apply,
            true,
            count,
            &text(&r, "source")?,
            &time(&r, "source_exported_at")?,
        )));
    }
    Ok(None)
}
pub(super) async fn upload(db: &mut PgConnection, q: Upload) -> Result<Value> {
    let mut scope = Scope::load(db, &q.p_room_id).await?;
    let request = uuid(&q.p_request_id)?;
    let mut archive = q.p_archive;
    if archive["version"] != 1 || !archive["room"].is_object() {
        return Err(BAD);
    }
    let count = archive["messages"].as_array().ok_or(BAD)?.len();
    let (size, hash) = {
        let encoded = canonical(&archive);
        (encoded.len(), digest(&encoded))
    };
    if count > 2000 || size > MAX_BYTES {
        return Err(ReadError::TooLarge);
    }
    let captured = at(field(&archive, "exported_at")?)?;
    let now = at(&scope.observed)?;
    if captured
        > now
            .checked_add(SignedDuration::from_secs(300))
            .map_err(|_| INVALID)?
    {
        return Err(BAD);
    }
    if archive["room"]["kind"].as_str() != Some(scope.kind.as_str()) {
        return Err(CONFLICT);
    }
    let source = match archive["format"].as_str() {
        Some(ARCHIVE) => {
            if archive["room"]["id"].as_str() != Some(scope.id.as_str()) {
                return Err(CONFLICT);
            }
            let proof = archive
                .as_object_mut()
                .ok_or(BAD)?
                .remove("proof")
                .ok_or(CONFLICT)?;
            let proof = proof.as_str().ok_or(CONFLICT)?;
            let key = version(proof)?;
            sqlx::query("select version from private.archives_versions where version=$1")
                .bind(key)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(CONFLICT)?;
            let expected = scope
                .proof(db, "file", &digest(&canonical(&archive)), Some(key))
                .await?;
            if expected != proof {
                return Err(CONFLICT);
            }
            "portal"
        }
        Some(HISTORY) => {
            if archive.as_object().ok_or(BAD)?.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "format"
                        | "version"
                        | "exported_at"
                        | "room"
                        | "has_older_messages"
                        | "next_before_at"
                        | "next_before_id"
                        | "messages"
                )
            }) {
                return Err(BAD);
            }
            "legacy"
        }
        _ => return Err(BAD),
    };
    if q.p_apply {
        scope = scope.lock(db, false).await?;
    }
    let items = archive["messages"].as_array_mut().ok_or(BAD)?;
    if source == "legacy" {
        legacy(db, &scope, items).await?;
    }
    let quota: Vec<(i32, bool, String)> = sqlx::query_as(
        "select byte_count::int,same_room,request_id::text from private.archives_quota",
    )
    .fetch_all(&mut *db)
    .await?;
    if quota.iter().any(|r| !r.1 && r.2 == request) {
        return Err(CONFLICT);
    }
    if let Some(result) = duplicate(db, &scope, &hash, &request, q.p_apply).await? {
        return Ok(result);
    }
    let ids = items
        .iter()
        .map(|m| uuid(field(m, "id")?))
        .collect::<Result<Vec<_>>>()?;
    let sql = if q.p_apply {
        "select id from private.archives_lock_message where id=any($1::text[]::uuid[]) order by id for share"
    } else {
        "select id from private.archives_live where id=any($1::text[]::uuid[])"
    };
    if sqlx::query(sql).bind(&ids).fetch_all(&mut *db).await?.len() != count {
        return Err(CONFLICT);
    }
    let captured = utc(captured);
    if !q.p_apply {
        return Ok(receipt(None, false, false, count, source, &captured));
    }
    if quota.len() >= 20
        || quota.iter().filter(|r| r.1).count() >= 5
        || quota.iter().map(|r| i64::from(r.0)).sum::<i64>() + size as i64 > 33554432
    {
        return Err(ReadError::RateLimited);
    }
    let fingerprint = scope.proof(db, "save", &hash, None).await?;
    let id:String=sqlx::query_scalar("insert into private.archives_write_archive(owner_id,room_id,request_id,fingerprint,byte_count,source,source_exported_at)
 values(auth.uid(),$1::text::uuid,$2::text::uuid,$3,$4,$5,$6::text::timestamptz) returning id::text")
 .bind(&scope.id).bind(request).bind(fingerprint).bind(size as i32).bind(source).bind(&captured).fetch_one(&mut *db).await?;
    let mut inputs = Vec::with_capacity(count);
    for (index, item) in items.iter_mut().enumerate() {
        let attachment = item.as_object_mut().ok_or(BAD)?.remove("attachment");
        item["attachment_hash"] = json!(
            attachment
                .filter(Value::is_object)
                .map(|file| digest(&canonical(&file)))
        );
        inputs.push((format!("archive:{id}:{}", index + 1), canonical(item)));
    }
    if count > 0 {
        let ciphertext = chat::encrypt_many(db, inputs).await?;
        if ciphertext.len() != count {
            return Err(INVALID);
        }
        let inserted=sqlx::query("insert into private.archives_write_entry(archive_id,position,message_id,ciphertext)
 select $1::text::uuid,x.pos::int,x.message_id::uuid,x.cipher from unnest($2::text[],$3::text[]) with ordinality as x(message_id,cipher,pos)")
 .bind(&id).bind(&ids).bind(ciphertext).execute(&mut *db).await?.rows_affected();
        if inserted != count as u64 {
            return Err(INVALID);
        }
    }
    audit(db, "chat.archive.imported", &id).await?;
    Ok(receipt(Some(&id), true, false, count, source, &captured))
}
