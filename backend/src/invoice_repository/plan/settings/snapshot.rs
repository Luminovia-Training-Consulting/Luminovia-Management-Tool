use super::*;
use sha2::{Digest, Sha256};
fn select(native: &Value, names: &[&str]) -> Result<Value> {
    let mut out = json!({});
    for &k in names {
        out[k] = native.get(k).ok_or(INVALID)?.clone();
    }
    Ok(out)
}
fn version(native: &Value, field: &str) -> Result<i32> {
    native[field]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or(INVALID)
}
fn publication(native: &Value) -> Result<Value> {
    let mut values = select(
        native,
        &[
            "state",
            "audience",
            "opens_at",
            "selection_ends_at",
            "can_schedule",
            "time_zone",
        ],
    )?;
    for field in ["opens_at", "selection_ends_at"] {
        if let Some(raw) = values[field].as_str() {
            let time = raw.parse::<jiff::Timestamp>().map_err(|_| INVALID)?;
            values[field] = json!(time.to_string().replace('Z', "+00:00"));
        }
    }
    let mut guests = Vec::new();
    for entry in native["invitees"].as_array().ok_or(INVALID)? {
        if entry["status"].as_str().is_some_and(|s| s != "cancelled") {
            guests.push(entry["id"].as_str().ok_or(INVALID)?);
        }
    }
    guests.sort_unstable();
    values["invitee_ids"] = json!(guests);
    Ok(values)
}

pub(super) async fn read(
    db: &mut PgConnection,
    kind: &str,
    target: Option<&str>,
    actor: &str,
) -> Result<Snapshot> {
    let mut scaled = None;
    let (number, values) = match kind {
        "assignment_customer_visibility" => {
            let n = call(db, "assignment_customer_settings", json!({})).await?;
            (
                version(&n, "revision")?,
                select(&n, &["mode", "lead_hours"])?,
            )
        }
        "chat_retention" => {
            sqlx::query("select version from private.messaging_retention where administrator")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            let n = call(db, "chat_retention_policy", json!({"p_room_id":target})).await?;
            (version(&n, "version")?, select(&n, &["hours"])?)
        }
        "lecturer_compensation_policy" => {
            let n = call(db, "commission_access", json!({})).await?;
            if n["can_manage_gross"] != true {
                return Err(DENIED);
            }
            let v = version(&n, "policy_version")?;
            // Numeric scale is part of PostgreSQL jsonb::text. The native JSON number
            // may already have lost trailing zeros after passing through serde_json.
            if let Some((regular, senior, revision)) =
                crate::invoice_repository::projection_dao::pricing_policy()
                    .record_optional::<(String, String, i32)>(&mut *db)
                    .await?
            {
                if revision != v {
                    return Err(STALE);
                }
                scaled = Some(format!(
                    r#"{{"senior_lecturer_percent": {senior}, "regular_lecturer_percent": {regular}}}"#
                ));
            } else if v != 0 {
                return Err(INVALID);
            }
            (
                v,
                select(&n, &["regular_lecturer_percent", "senior_lecturer_percent"])?,
            )
        }
        "notification_channels" => {
            let n = call(db, "notification_channel_preferences", json!({})).await?;
            (version(&n, "version")?, select(&n, &["channels"])?)
        }
        "course_chat_protection" => {
            let n = call(db, "course_chat_protection", json!({"p_run_id":null})).await?;
            (
                version(&n["global"], "version")?,
                select(&n["global"], &["enabled"])?,
            )
        }
        "job_publication_window" => {
            let n = call(db, "job_publication_plan", json!({"p_job_id":target})).await?;
            (version(&n, "version")?, publication(&n)?)
        }
        "taxonomy_topic" => {
            let r=sqlx::query("select t.label_de,t.label_en,t.kind::text,t.parent_id::text,t.aliases,t.description_de,t.description_en,t.archived_at is not null as archived,t.version
 from private.knowledge_topics t where t.id=$1::text::uuid and exists(select from private.reader_grants where permission='taxonomy.manage')")
 .bind(target).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            (
                r.try_get("version")?,
                json!({
                "label_de":r.try_get::<String,_>("label_de")?,"label_en":r.try_get::<String,_>("label_en")?,
                "kind":r.try_get::<String,_>("kind")?,"parent_id":r.try_get::<Option<String>,_>("parent_id")?,
                "aliases":r.try_get::<Vec<String>,_>("aliases")?,"description_de":r.try_get::<String,_>("description_de")?,
                "description_en":r.try_get::<String,_>("description_en")?,"archived":r.try_get::<bool,_>("archived")?
                }),
            )
        }
        "announcement_draft" => {
            let n = call(db, "admin_announcement", json!({"p_id":target})).await?;
            if !n["draft"].is_object() {
                return Err(DENIED);
            }
            let mut values = select(&n["draft"], DRAFT)?;
            values["archived"] = json!(!n["archived_at"].is_null());
            (version(&n, "version")?, values)
        }
        _ => return Err(BAD),
    };
    let owner = (kind == "notification_channels").then_some(actor);
    let source = if let Some(raw) = scaled {
        format!("[{}, null, null, {number}, {raw}]", canonical(&json!(kind)))
    } else {
        canonical(&json!([kind, target, owner, number, values]))
    };
    let revision = format!("{:x}", Sha256::digest(source.as_bytes()));
    Ok(Snapshot {
        values,
        version: number,
        revision,
    })
}
