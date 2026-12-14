//! Portable company and programme resources. All writes go through the
//! original Rust handlers in the plan's transaction.
use super::*;
use sha2::{Digest, Sha256};
mod programme;

pub(super) async fn apply(db: &mut PgConnection, op: Operation<'_>) -> Result<Value> {
    if !matches!(
        op.kind,
        "company_class" | "company_contact" | "learning_program"
    ) || !matches!(op.action, "read" | "create" | "update" | "archive")
        || !op.values.is_object()
        || canonical(&op.values).len() > 160000
    {
        return Err(BAD);
    }
    let target = op.id.map(id).transpose()?;
    set_target(db, target.as_deref().unwrap_or("")).await?;
    sqlx::query("select id from private.plan_learning_scope")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let mut changes = op.values;
    let empty = changes == json!({});
    if op.action == "read" {
        if op.revision.is_some() || !empty {
            return Err(BAD);
        }
        return snapshot(db, op.kind, target.as_deref().ok_or(BAD)?).await;
    }
    if (op.action == "create") != target.is_none() || target.is_some() != op.revision.is_some() {
        return Err(BAD);
    }
    if op.action == "archive" {
        if op.kind == "company_class" || !empty {
            return Err(BAD);
        }
        changes = json!({"archived":true});
    }
    let requested = changes
        .as_object_mut()
        .ok_or(BAD)?
        .remove("organisation_id")
        .map(|v| id(v.as_str().ok_or(BAD)?))
        .transpose()?;
    let org = if let Some(key) = target.as_deref() {
        let current = snapshot(db, op.kind, key).await?;
        let original = current["values"]["organisation_id"]
            .as_str()
            .ok_or(INVALID)?;
        if requested.as_deref().is_some_and(|s| s != original) {
            return Err(BAD);
        }
        original.to_owned()
    } else {
        requested.ok_or(BAD)?
    };
    if changes == json!({}) {
        return Err(BAD);
    }
    let private = lock(db, op.kind, target.as_deref(), &org).await?;
    validate(op.kind, &changes)?;
    let mut next = if let Some(key) = target.as_deref() {
        let mut current = snapshot(db, op.kind, key).await?;
        if current["revision"].as_str() != op.revision {
            return Err(STALE);
        }
        current["values"].take()
    } else {
        json!({})
    };
    for (k, v) in changes.as_object().ok_or(BAD)? {
        next[k] = v.clone();
    }
    let key =
        match op.kind {
            "company_class" => {
                let name = next["name"].as_str().ok_or(BAD)?;
                let result=call(db,"save_company_dispatch_class",json!({
 "p_organisation_id":org,"p_class_id":target,"p_name":name,"p_meeting_url":private
 })).await?;
                match target {
                    Some(key) => key,
                    None => result["classes"]
                        .as_array()
                        .ok_or(INVALID)?
                        .iter()
                        .find(|row| row["name"] == name.trim())
                        .and_then(|row| row["id"].as_str())
                        .ok_or(INVALID)?
                        .to_owned(),
                }
            }
            "company_contact" => {
                for (k, max) in [("position", 120), ("phone", 50)] {
                    if next[k].as_str().is_some_and(|s| s.chars().count() > max) {
                        return Err(BAD);
                    }
                }
                next.as_object_mut()
                    .ok_or(INVALID)?
                    .remove("organisation_id");
                next["notes"] = json!(private.unwrap_or_default());
                call(
                    db,
                    "save_organisation_contact",
                    json!({"p_id":target,"p_organisation_id":org,"p_payload":next}),
                )
                .await?
                .as_str()
                .ok_or(INVALID)?
                .to_owned()
            }
            "learning_program" => programme::save(db, target, &org, &next, &changes).await?,
            _ => return Err(BAD),
        };
    set_target(db, &key).await?;
    snapshot(db, op.kind, &key).await
}

async fn set_target(db: &mut PgConnection, key: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.plan_learning_target',$1,true),set_config('luminovia.path_program',$1,true)")
 .bind(key).execute(db).await?;
    Ok(())
}
async fn snapshot(db: &mut PgConnection, kind: &str, key: &str) -> Result<Value> {
    let (revision, values): (String, Value) = match kind {
        "company_class" => {
            let r = sqlx::query(
                "select organisation_id::text,name,revision from private.plan_learning_class",
            )
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
            (
                r.try_get("revision")?,
                json!({"organisation_id":r.try_get::<String,_>("organisation_id")?,"name":r.try_get::<String,_>("name")?}),
            )
        }
        "company_contact" => {
            let r=sqlx::query("select organisation_id::text,name,position,email,phone,archived_at is not null as archived,revision from private.plan_learning_contact").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            let mut values = json!({"archived":r.try_get::<bool,_>("archived")?});
            for field in ["organisation_id", "name", "position", "email", "phone"] {
                values[field] = json!(r.try_get::<Option<String>, _>(field)?);
            }
            (r.try_get("revision")?, values)
        }
        "learning_program" => programme::snapshot(db).await?,
        _ => return Err(BAD),
    };
    let encoded = canonical(&json!([kind, key, revision, values]));
    let hash = format!("{:x}", Sha256::digest(encoded.as_bytes()));
    Ok(json!({"id":key,"revision":hash,"values":values}))
}

async fn lock(
    db: &mut PgConnection,
    kind: &str,
    key: Option<&str>,
    org: &str,
) -> Result<Option<String>> {
    match kind {
        "company_class" => {
            sqlx::query(
                "select id from private.class_directory where id=$1::text::uuid and enabled",
            )
            .bind(org)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
            sqlx::query("select pg_advisory_xact_lock(hashtextextended('course-class:'||$1,0))")
                .bind(org)
                .execute(&mut *db)
                .await?;
            if key.is_some() {
                return sqlx::query_scalar("select meeting_url from private.plan_learning_lock_class where organisation_id=$1::text::uuid for update")
 .bind(org).fetch_optional(db).await?.ok_or(DENIED);
            }
        }
        "company_contact" => {
            sqlx::query("select id from private.path_lock_profile where id=auth.uid() for share")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            sqlx::query("select id from private.plan_learning_scope where contacts")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            if key.is_some() {
                return sqlx::query_scalar("select notes from private.plan_learning_lock_contact where organisation_id=$1::text::uuid for update")
 .bind(org).fetch_optional(db).await?.ok_or(DENIED);
            }
        }
        "learning_program" => {
            sqlx::query("select id from private.paths_orgs where manager and id=$1::text::uuid")
                .bind(org)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            if let Some(key) = key {
                sqlx::query(
                    "select pg_advisory_xact_lock(hashtextextended('learning-program:'||$1,0))",
                )
                .bind(key)
                .execute(&mut *db)
                .await?;
                sqlx::query("select id from private.path_write_program where organisation_id=$1::text::uuid for update")
 .bind(org).fetch_optional(db).await?.ok_or(DENIED)?;
            }
        }
        _ => return Err(BAD),
    }
    Ok(None)
}
fn validate(kind: &str, changes: &Value) -> Result<()> {
    for (key, value) in changes.as_object().ok_or(BAD)? {
        let ok = match (kind, key.as_str()) {
            ("company_class", "name")
            | ("company_contact", "name" | "position" | "email" | "phone")
            | ("learning_program", "title" | "description") => value.is_string(),
            ("company_contact" | "learning_program", "archived")
            | ("learning_program", "sequential") => value.is_boolean(),
            ("learning_program", "course_ids" | "path_rules") => value.is_array(),
            ("learning_program", "curriculum") => value.is_null() || value.is_object(),
            _ => false,
        };
        if !ok {
            return Err(BAD);
        }
    }
    Ok(())
}
