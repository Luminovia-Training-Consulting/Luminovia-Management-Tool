//! Settings are a projection of the native editor state. Only the native
//! handlers mutate records, create receipts or emit audit events.
use super::*;
mod snapshot;
mod update;
const TOPIC: &[&str] = &[
    "label_de",
    "label_en",
    "kind",
    "parent_id",
    "aliases",
    "description_de",
    "description_en",
];
const DRAFT: &[&str] = &[
    "title_de",
    "title_en",
    "body_de",
    "body_en",
    "important",
    "audience_roles",
    "starts_at",
    "ends_at",
    "time_zone",
];
struct Snapshot {
    values: Value,
    version: i32,
    revision: String,
}
fn fields(v: &Value, allowed: &[&str], archive: bool) -> Result<()> {
    let object = v.as_object().ok_or(BAD)?;
    for (name, value) in object {
        if archive && name == "archived" && value.is_boolean() {
            continue;
        }
        if !allowed.contains(&name.as_str()) {
            return Err(BAD);
        }
    }
    Ok(())
}
fn merged(current: &Value, patch: &Value) -> Result<Value> {
    let mut next = current.as_object().ok_or(INVALID)?.clone();
    next.extend(patch.as_object().ok_or(BAD)?.clone());
    Ok(Value::Object(next))
}
async fn draft(
    db: &mut PgConnection,
    target: Option<&str>,
    action: &str,
    version: i32,
    request: &str,
    values: Value,
) -> Result<Value> {
    call(db,"manage_announcement",json!({"p_id":target,"p_action":action,"p_expected_version":version,"p_request_id":request,"p_payload":values})).await
}
async fn topic(
    db: &mut PgConnection,
    target: Option<&str>,
    version: i32,
    values: &Value,
) -> Result<Value> {
    call(
        db,
        "save_taxonomy_topic",
        json!({"p_id":target,"p_version":version,"p_payload":values}),
    )
    .await
}
async fn create(db: &mut PgConnection, op: &Operation<'_>) -> Result<String> {
    if op.id.is_some() || op.revision.is_some() {
        return Err(BAD);
    }
    match op.kind {
        "taxonomy_topic" => {
            fields(&op.values, TOPIC, false)?;
            let created = topic(db, None, 0, &op.values).await?;
            id(created.as_str().ok_or(INVALID)?)
        }
        "announcement_draft" => {
            fields(&op.values, DRAFT, false)?;
            let values = merged(
                &json!({"important":false,"audience_roles":[],"time_zone":"Europe/Berlin"}),
                &op.values,
            )?;
            let created = draft(db, None, "save", 0, op.request, values).await?;
            id(created["id"].as_str().ok_or(INVALID)?)
        }
        _ => Err(BAD),
    }
}
pub(super) async fn apply(db: &mut PgConnection, op: Operation<'_>) -> Result<Value> {
    let object = op.values.as_object().ok_or(BAD)?;
    match op.action {
        "read" if object.is_empty() && op.revision.is_none() => {}
        "create" | "update" if !object.is_empty() => {
            id(op.request)?;
        }
        _ => return Err(BAD),
    }
    // The plan coordinator locks the active profile and roles for writes.
    let actor=sqlx::query_scalar::<_,String>("select a.id::text from private.reader_identity a cross join private.reader_installation i where a.operational and i.edition='internal'")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let key = if op.action == "create" {
        Some(create(db, &op).await?)
    } else {
        op.id.map(id).transpose()?
    };
    let target = key.as_deref();
    match op.kind {
        "job_publication_window" | "taxonomy_topic" | "announcement_draft" if target.is_some() => {}
        "assignment_customer_visibility"
        | "lecturer_compensation_policy"
        | "notification_channels"
        | "course_chat_protection"
            if target.is_none() => {}
        "chat_retention" => {}
        _ => return Err(BAD),
    }
    let mut current = snapshot::read(db, op.kind, target, &actor).await?;
    if op.action == "update" {
        if op.revision != Some(current.revision.as_str()) {
            return Err(STALE);
        }
        update::save(db, &op, target, &current).await?;
        current = snapshot::read(db, op.kind, target, &actor).await?;
    }
    let mut out = json!({"revision":current.revision,"values":current.values});
    if let Some(target) = target {
        out["id"] = json!(target)
    }
    Ok(out)
}
