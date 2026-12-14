//! Only a single authorized document or version may cross this boundary.
//! The adapter repeats the lookup after Storage and after the audit receipt.
use super::*;
use sqlx::Row;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lookup {
    p_document_id: String,
    p_version_id: Option<String>,
}

pub(super) async fn lookup(db: &mut PgConnection, p: Lookup) -> Result<Value> {
    let key = id(&p.p_document_id)?;
    let version = p.p_version_id.as_deref().map(id).transpose()?;
    target(db, &key, version.as_deref(), None).await?;
    let Some(row) = sqlx::query(
        "select id::text,owner_id::text,scope,kind,room_id::text,job_id::text,
        current_version_id::text,original_name,mime_type,size_bytes,status,object_path,sha256
        from private.filing_delivery",
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(Value::Null);
    };
    let expected = version.as_deref().unwrap_or(&key);
    if row.try_get::<&str, _>("id")? != expected {
        return Err(DENIED);
    }
    let mut out = json!({
        "id":expected,
        "status":row.try_get::<&str,_>("status")?,
        "original_name":row.try_get::<&str,_>("original_name")?,
        "mime_type":row.try_get::<&str,_>("mime_type")?,
        "size_bytes":row.try_get::<i64,_>("size_bytes")?
    });
    if version.is_some() {
        out["sha256"] = json!(row.try_get::<Option<&str>, _>("sha256")?);
        if out["status"] == "clean" {
            out["object_path"] = json!(row.try_get::<&str, _>("object_path")?);
        }
    } else {
        for field in [
            "owner_id",
            "scope",
            "kind",
            "room_id",
            "job_id",
            "current_version_id",
        ] {
            out[field] = json!(row.try_get::<Option<&str>, _>(field)?);
        }
        out["deleted_at"] = Value::Null;
    }
    Ok(out)
}
