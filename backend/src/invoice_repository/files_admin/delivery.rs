//! Only a single authorized document or version may cross this boundary.
//! The adapter repeats the lookup after Storage and after the audit receipt.
use super::*;
use sqlx::Row;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lookup {
    p_document_id: String,
    p_version_id: Option<String>,
    #[serde(default)]
    p_upload_state: bool,
}

pub(super) async fn lookup(db: &mut PgConnection, p: Lookup) -> Result<Value> {
    let key = id(&p.p_document_id)?;
    let requested = p.p_version_id.as_deref().map(id).transpose()?;
    // Upload checks must verify the exact requested version. Select the
    // authorized document and its current revision in one statement.
    let (version, query) = if p.p_upload_state {
        if requested.is_none() {
            return Err(BAD);
        }
        (
            None,
            crate::invoice_repository::projection_dao::filing_upload_state(),
        )
    } else {
        (
            requested.as_deref(),
            crate::invoice_repository::projection_dao::filing_delivery(),
        )
    };
    target(db, &key, version, None).await?;
    let Some(row) = query.row_optional(db).await? else {
        return Ok(Value::Null);
    };
    let expected = version.unwrap_or(&key);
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
        if p.p_upload_state {
            return Ok(upload_state(
                out,
                requested.as_deref().ok_or(BAD)?,
                row.try_get("version_status")?,
                row.try_get("sha256")?,
            ));
        }
    }
    Ok(out)
}

fn upload_state(
    document: Value,
    requested: &str,
    status: Option<&str>,
    digest: Option<&str>,
) -> Value {
    let version = status
        .filter(|_| document["current_version_id"].as_str() == Some(requested))
        .map(|status| json!({"id":requested, "status":status, "sha256":digest}));
    json!({"document":document,"version":version})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_delivery_shapes_remain_explicit_and_upload_state_is_opt_in() {
        for body in [
            json!({"p_document_id":"a"}),
            json!({"p_document_id":"a","p_version_id":"b"}),
        ] {
            assert!(
                !serde_json::from_value::<Lookup>(body)
                    .unwrap()
                    .p_upload_state
            );
        }
        assert!(
            serde_json::from_value::<Lookup>(json!({"p_document_id":"a","p_upload_state":"true"}))
                .is_err()
        );
        assert!(
            serde_json::from_value::<Lookup>(json!({"p_document_id":"a","actor_id":"other"}))
                .is_err()
        );
    }

    #[test]
    fn upload_checks_never_disclose_a_different_revisions_digest() {
        let doc = json!({"id":"doc","current_version_id":"current","status":"clean"});
        let snapshot = upload_state(doc.clone(), "current", Some("scanning"), None);
        assert_eq!(
            snapshot["version"],
            json!({"id":"current","status":"scanning","sha256":null})
        );
        for (requested, status) in [("older", Some("clean")), ("current", None)] {
            let snapshot = upload_state(doc.clone(), requested, status, Some("secret"));
            assert_eq!(snapshot["document"], doc);
            assert!(snapshot["version"].is_null());
            assert!(!snapshot.to_string().contains("secret"));
        }
    }
}
