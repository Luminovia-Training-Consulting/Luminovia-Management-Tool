//! Portable account preference fragments without contact details or capability flags.
use super::*;
use sha2::{Digest, Sha256};

struct Snapshot {
    version: i32,
    result: Value,
}

fn getter(kind: &str) -> Result<(&'static str, &'static [&'static str])> {
    Ok(match kind {
        "notification_preferences" => (
            "notification_preferences",
            &[
                "chat",
                "forum",
                "job_updates",
                "reminders",
                "events",
                "invoices",
            ],
        ),
        "contact_visibility" => (
            "contact_visibility_preferences",
            &["email_visible", "phone_visible"],
        ),
        "ui_preferences" => (
            "ui_preferences",
            &["language", "theme", "sidebar_collapsed"],
        ),
        "calendar_colors" => (
            "get_my_calendar_color_preferences",
            &[
                "personal_event_color",
                "assignment_event_color",
                "customer_event_color",
            ],
        ),
        "dashboard_preferences" => ("dashboard_preferences", &["widget_order", "hidden_widgets"]),
        "attention_preferences" => (
            "attention_preferences",
            &["enabled", "start_time", "end_time", "time_zone"],
        ),
        "profile_topic_preferences" => ("profile_topic_preferences", &["visible"]),
        "delivery_preferences" => (
            "delivery_preferences",
            &["email_enabled", "quiet_start", "quiet_end", "time_zone"],
        ),
        "announcement_publication" => ("admin_announcement", &[]),
        _ => return Err(BAD),
    })
}

async fn snapshot(
    db: &mut PgConnection,
    kind: &str,
    key: Option<&str>,
    actor: &str,
) -> Result<Snapshot> {
    let (name, editable) = getter(kind)?;
    let args = key.map_or_else(|| json!({}), |id| json!({"p_id":id}));
    let native = call(db, name, args).await?;
    let version = native["version"]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or(DENIED)?;
    let values = if kind == "announcement_publication" {
        let draft = &native["draft"];
        let published = &native["published"];
        json!({
            "archived": !native["archived_at"].is_null(),
            "has_publication": published.is_object(),
            "has_unpublished_changes": draft.is_object() && draft["id"] != published["id"],
            "important": draft["important"],
            "audience_roles": draft["audience_roles"],
            "starts_at": draft["starts_at"],
            "ends_at": draft["ends_at"],
            "time_zone": draft["time_zone"],
        })
    } else {
        let fields = native.as_object().ok_or(DENIED)?;
        let pairs = editable
            .iter()
            .filter_map(|field| {
                fields
                    .get(*field)
                    .map(|value| ((*field).to_owned(), value.clone()))
            })
            .collect::<serde_json::Map<_, _>>();
        if pairs.is_empty() {
            return Err(DENIED);
        }
        Value::Object(pairs)
    };
    let digest = format!(
        "{:x}",
        Sha256::digest(canonical(&json!([kind, actor, key, version, values])).as_bytes())
    );
    let mut result = json!({"values":values,"revision":digest});
    if let Some(key) = key {
        result["id"] = json!(key);
    }
    Ok(Snapshot { version, result })
}

async fn lock(db: &mut PgConnection, ui: bool) -> Result<()> {
    let profile = if ui {
        "select id from private.plan_preferences_profile for update"
    } else {
        "select id from private.plan_preferences_profile for share"
    };
    sqlx::query(profile)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.plan_preferences_roles order by role for share")
        .fetch_all(db)
        .await?;
    Ok(())
}

pub(super) async fn apply(db: &mut PgConnection, op: Operation<'_>) -> Result<Value> {
    if !matches!(op.action, "read" | "update") {
        return Err(BAD);
    }
    let patch = op.values.as_object().ok_or(BAD)?;
    let key = op.id.map(id).transpose()?;
    if key.is_some() != (op.kind == "announcement_publication") {
        return Err(BAD);
    }
    let actor: String = sqlx::query_scalar("select id::text from private.plan_preferences_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if op.action == "read" {
        if op.revision.is_some() || !patch.is_empty() {
            return Err(BAD);
        }
        return Ok(snapshot(db, op.kind, key.as_deref(), &actor).await?.result);
    }
    let revision = op
        .revision
        .filter(|value| {
            value.len() == 64 && value.bytes().all(|c| matches!(c,b'0'..=b'9' | b'a'..=b'f'))
        })
        .ok_or(BAD)?;
    if patch.is_empty() {
        return Err(BAD);
    }
    let request = id(op.request)?;
    lock(db, op.kind == "ui_preferences").await?;
    let current = snapshot(db, op.kind, key.as_deref(), &actor).await?;
    if current.result["revision"].as_str() != Some(revision) {
        return Err(STALE);
    }
    if op.kind == "announcement_publication" {
        let operation = patch
            .get("operation")
            .and_then(Value::as_str)
            .filter(|value| matches!(*value, "publish" | "archive" | "recover"))
            .ok_or(BAD)?;
        if patch.len() != 1 {
            return Err(BAD);
        }
        call(
            db,
            "manage_announcement",
            json!({
                "p_id":key,"p_action":operation,"p_expected_version":current.version,
                "p_request_id":request,"p_payload":{},
            }),
        )
        .await?;
        return Ok(snapshot(db, op.kind, key.as_deref(), &actor).await?.result);
    }

    let existing = current.result["values"].as_object().ok_or(INVALID)?;
    if patch.keys().any(|field| !existing.contains_key(field)) {
        return Err(BAD);
    }
    let mut merged = existing.clone();
    merged.extend(patch.clone());
    if merged == *existing {
        return Ok(current.result);
    }
    let next = Value::Object(merged);
    let version = current.version;
    match op.kind {
        "notification_preferences" => {
            update(db, "save_notification_preferences", version, next).await?
        }
        "contact_visibility" => {
            update(db, "save_contact_visibility_preferences", version, next).await?
        }
        "ui_preferences" => {
            call(db, "save_ui_preferences", json!({"p_patch":op.values})).await?;
        }
        "calendar_colors" => {
            let color = |k: &str| next[k].as_str().ok_or(BAD);
            call(
                db,
                "save_my_calendar_color_preferences",
                json!({
                    "p_expected_version":version,
                    "p_personal_event_color":color("personal_event_color")?,
                    "p_assignment_event_color":color("assignment_event_color")?,
                    "p_customer_event_color":color("customer_event_color")?,
                }),
            )
            .await?;
        }
        "dashboard_preferences" => update(db, "save_dashboard_preferences", version, next).await?,
        "attention_preferences" => update(db, "save_attention_preferences", version, next).await?,
        "profile_topic_preferences" => {
            let visible = next["visible"].as_bool().ok_or(BAD)?;
            call(
                db,
                "save_profile_topic_preferences",
                json!({"p_visible":visible,"p_expected_version":version}),
            )
            .await?;
        }
        "delivery_preferences" => update(db, "save_delivery_preferences", version, next).await?,
        _ => return Err(BAD),
    }
    Ok(snapshot(db, op.kind, key.as_deref(), &actor).await?.result)
}

async fn update(
    db: &mut PgConnection,
    name: &'static str,
    version: i32,
    payload: Value,
) -> Result<()> {
    call(
        db,
        name,
        json!({"p_expected_version":version,"p_payload":payload}),
    )
    .await?;
    Ok(())
}
