use super::*;
fn channels(current: &Value, patch: &Value) -> Result<Value> {
    fields(patch, &["channels"], false)?;
    let mut channels = current["channels"].clone();
    let changes = &patch["channels"];
    fields(changes, &["email", "push"], false)?;
    let changes = changes.as_object().ok_or(BAD)?;
    if changes.is_empty() {
        return Err(BAD);
    }
    for (name, values) in changes {
        if !values.as_object().is_some_and(|obj| !obj.is_empty()) {
            return Err(BAD);
        }
        channels[name] = merged(&channels[name], values)?;
    }
    Ok(channels)
}
async fn publication(
    db: &mut PgConnection,
    op: &Operation<'_>,
    target: Option<&str>,
    version: i32,
) -> Result<()> {
    let patch = &op.values;
    let action = patch["operation"].as_str().ok_or(BAD)?;
    match action {
        "schedule" => {
            fields(
                patch,
                &[
                    "operation",
                    "audience",
                    "opens_at",
                    "selection_ends_at",
                    "lecturer_ids",
                ],
                false,
            )?;
            let text = patch["opens_at"].as_str().ok_or(BAD)?;
            let explicit = text.ends_with('Z')
                || matches!(
                    text.as_bytes(),
                    [
                        ..,
                        b'+' | b'-',
                        b'0'..=b'9',
                        b'0'..=b'9',
                        b':',
                        b'0'..=b'9',
                        b'0'..=b'9'
                    ]
                );
            if !explicit
                || !patch["audience"].is_string()
                || !(patch["selection_ends_at"].is_null() || patch["selection_ends_at"].is_string())
                || !patch["lecturer_ids"]
                    .as_array()
                    .is_some_and(|v| v.iter().all(Value::is_string))
            {
                return Err(BAD);
            }
            let opening = text.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
            let now: String = sqlx::query_scalar("select clock_timestamp()::text")
                .fetch_one(&mut *db)
                .await?;
            if opening <= crate::invoice_repository::period::stamp(&now)? {
                return Err(BAD);
            }
        }
        "cancel" => fields(patch, &["operation"], false)?,
        "cancel_invitation" => {
            fields(patch, &["operation", "lecturer_id"], false)?;
            id(patch["lecturer_id"].as_str().ok_or(BAD)?)?;
        }
        _ => return Err(BAD),
    }
    let mut payload = patch.clone();
    payload.as_object_mut().ok_or(BAD)?.remove("operation");
    call(db,"job_publication_action",json!({"p_job_id":target,"p_action":action,"p_expected_version":version,"p_request_id":op.request,"p_payload":payload})).await?;
    Ok(())
}
async fn content(
    db: &mut PgConnection,
    op: &Operation<'_>,
    target: Option<&str>,
    current: &Snapshot,
    mut next: Value,
) -> Result<()> {
    let taxonomy = op.kind == "taxonomy_topic";
    fields(&op.values, if taxonomy { TOPIC } else { DRAFT }, true)?;
    if next == current.values {
        return Ok(());
    }
    let archived = next
        .as_object_mut()
        .ok_or(INVALID)?
        .remove("archived")
        .and_then(|v| v.as_bool())
        .ok_or(INVALID)?;
    let mut old = current.values.clone();
    let prior = old
        .as_object_mut()
        .ok_or(INVALID)?
        .remove("archived")
        .and_then(|v| v.as_bool())
        .ok_or(INVALID)?;
    let version = current.version;
    if archived != prior {
        if old != next {
            return Err(BAD);
        }
        if taxonomy {
            call(
                db,
                "set_taxonomy_topic_archived",
                json!({"p_id":target,"p_archived":archived,"p_version":version}),
            )
            .await?;
        } else {
            let published=sqlx::query_scalar::<_,bool>("select published_revision_id is not null from private.assist_admin where id=$1::text::uuid")
 .bind(target).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            if published {
                return Err(BAD);
            }
            draft(
                db,
                target,
                if archived { "archive" } else { "recover" },
                version,
                op.request,
                json!({}),
            )
            .await?;
        }
    } else if taxonomy {
        topic(db, target, version, &next).await?;
    } else {
        draft(db, target, "save", version, op.request, next).await?;
    }
    Ok(())
}

pub(super) async fn save(
    db: &mut PgConnection,
    op: &Operation<'_>,
    target: Option<&str>,
    current: &Snapshot,
) -> Result<()> {
    let patch = &op.values;
    let next = merged(&current.values, patch)?;
    let version = current.version;
    match op.kind {
        "assignment_customer_visibility" => {
            fields(patch, &["mode", "lead_hours"], false)?;
            if !next["mode"].is_string() || !next["lead_hours"].as_u64().is_some_and(|v| v <= 9999)
            {
                return Err(BAD);
            }
            call(db,"save_assignment_customer_settings",json!({"p_mode":next["mode"],"p_lead_hours":next["lead_hours"],"p_expected_revision":version})).await?;
        }
        "chat_retention" => {
            fields(patch, &["hours"], false)?;
            let hours = match patch["hours"].as_f64() {
                Some(value)
                    if crate::chat_retention::PERIODS
                        .iter()
                        .any(|&h| f64::from(h) == value) =>
                {
                    Some(value as i32)
                }
                None if patch["hours"].is_null() && target.is_some() => None,
                _ => return Err(BAD),
            };
            call(
                db,
                "set_chat_retention_policy",
                json!({"p_room_id":target,"p_hours":hours,"p_expected_version":version}),
            )
            .await?;
        }
        "lecturer_compensation_policy" => {
            fields(
                patch,
                &["regular_lecturer_percent", "senior_lecturer_percent"],
                false,
            )?;
            if !next["regular_lecturer_percent"].is_number()
                || !next["senior_lecturer_percent"].is_number()
            {
                return Err(BAD);
            }
            call(db,"configure_compensation_policy",json!({"p_regular_percent":next["regular_lecturer_percent"],"p_senior_percent":next["senior_lecturer_percent"],"p_expected_version":version})).await?;
        }
        "notification_channels" => {
            let payload = channels(&current.values, patch)?;
            call(
                db,
                "save_notification_channel_preferences",
                json!({"p_payload":payload,"p_expected_version":version}),
            )
            .await?;
        }
        "course_chat_protection" => {
            fields(patch, &["enabled"], false)?;
            let enabled = patch["enabled"].as_bool().ok_or(BAD)?;
            call(db,"set_course_chat_protection",json!({"p_run_id":null,"p_global":true,"p_enabled":enabled,"p_expected_version":version})).await?;
        }
        "job_publication_window" => publication(db, op, target, version).await?,
        "taxonomy_topic" | "announcement_draft" => content(db, op, target, current, next).await?,
        _ => return Err(BAD),
    }
    Ok(())
}
