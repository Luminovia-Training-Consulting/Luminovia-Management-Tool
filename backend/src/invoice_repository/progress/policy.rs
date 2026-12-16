use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_run_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_run_id: String,
    p_action: String,
    p_payload: Value,
    p_expected_version: i32,
}

async fn framework(db: &mut PgConnection) -> Result<Value> {
    let revision = crate::invoice_repository::ordered_rows::number(
        db,
        sqlx::query("select revision from private.progress_framework"),
    )
    .await?;
    let Some(revision) = revision else {
        return Ok(Value::Null);
    };
    let body: Option<String> = sqlx::query_scalar(
        "select content::text from private.progress_framework where revision=$1",
    )
    .bind(revision)
    .fetch_optional(db)
    .await?
    .flatten();
    match body {
        Some(body) => framework_record(revision, &body),
        None => Ok(Value::Null),
    }
}

pub(super) fn framework_record(revision: i32, body: &str) -> Result<Value> {
    let mut value = parse(body)?;
    for k in ["competencies", "levels"] {
        let entries = value[k].as_array_mut().ok_or(INVALID)?;
        for entry in entries.iter_mut() {
            entry.as_object_mut().ok_or(INVALID)?.remove("description");
        }
        if entries.is_empty() {
            value[k] = Value::Null;
        }
    }
    Ok(
        json!({"pin_version":revision,"title":value["title"],"competencies":value["competencies"],"levels":value["levels"]}),
    )
}
async fn policy(db: &mut PgConnection, version: Option<i32>) -> Result<Value> {
    let latest = match version {
        Some(version) => Some(version),
        None => {
            super::super::ordered_rows::number(
                db,
                sqlx::query("select version from private.progress_policies"),
            )
            .await?
        }
    };
    let Some(latest) = latest else {
        return Ok(Value::Null);
    };
    let row = sqlx::query(policy_fields!(
        "select",
        "from private.progress_policies p where p.version=$1"
    ))
    .bind(latest)
    .fetch_optional(db)
    .await?;
    row.as_ref()
        .map(policy_record)
        .transpose()
        .map(|r| r.unwrap_or(Value::Null))
}

pub(super) async fn read(db: &mut PgConnection, input: Key) -> Result<Value> {
    let ctx = context(db, &id(&input.p_run_id)?, None).await?;
    let manage = ctx.try_get::<bool, _>("manager")? && ctx.try_get::<bool, _>("writable")?;
    let latest = policy(db, None).await?;
    let framework = framework(db).await?;
    let assignments = sqlx::query_as::<_, (String, String)>(
        "select id::text,title from private.progress_assignments a order by title,a.id",
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(id, title)| json!({"id":id,"title":title}))
    .collect::<Vec<_>>();
    Ok(json!({"head":latest,"framework":framework,"assignments":assignments,"can_manage":manage}))
}
fn optional_id(value: &Value) -> Result<Option<String>> {
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(id(value.as_str().ok_or(BAD)?)?))
}
fn number(value: &Value) -> Result<i32> {
    if let Some(s) = value.as_str() {
        return s.parse().map_err(|_| BAD);
    }
    i32::try_from(value.as_i64().ok_or(BAD)?).map_err(|_| BAD)
}
fn deadline(value: &Value) -> Result<Option<String>> {
    if value.is_null() {
        return Ok(None);
    }
    let raw = value.as_str().ok_or(BAD)?;
    if !raw.is_ascii() || raw.len() < 20 {
        return Err(BAD);
    }
    let (date, zone) = if let Some(date) = raw.strip_suffix('Z') {
        (date, "Z")
    } else {
        raw.split_at(raw.len() - 6)
    };
    let bytes = date.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || (date.len() != 19
            && (!(21..=26).contains(&date.len())
                || bytes[19] != b'.'
                || !bytes[20..].iter().all(u8::is_ascii_digit)))
        || (zone != "Z"
            && (!matches!(zone.as_bytes()[0], b'+' | b'-') || zone.as_bytes()[3] != b':'))
    {
        return Err(BAD);
    }
    let at = raw.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
    Ok(Some(at.to_string()))
}
async fn publish(db: &mut PgConnection, run: &str, p: &Value, revision: i32) -> Result<()> {
    let percent = i32::try_from(p["attendance_percent"].as_i64().ok_or(BAD)?).map_err(|_| BAD)?;
    if !(1..=100).contains(&percent) {
        return Err(BAD);
    }
    let require = p["lecturer_verification"].as_bool().ok_or(BAD)?;
    let target = deadline(&p["target_at"])?;
    let assignment = optional_id(&p["assignment_id"])?;
    let pin = if p["competency_pin"].is_null() {
        None
    } else {
        Some(number(&p["competency_pin"])?)
    };
    let competency = optional_id(&p["competency_id"])?;
    let level = optional_id(&p["minimum_level_id"])?;
    if let Some(key) = &assignment {
        sqlx::query("select id from private.progress_assignments where id=$1::text::uuid")
            .bind(key)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    }
    if pin.is_some() != competency.is_some() || pin.is_some() != level.is_some() {
        return Err(BAD);
    }
    if let Some(n) = pin {
        let current = framework(db).await?;
        let contains = |key: &str, id: Option<&str>| {
            current[key]
                .as_array()
                .is_some_and(|items| items.iter().any(|entry| entry["id"].as_str() == id))
        };
        if current["pin_version"] != n
            || !contains("competencies", competency.as_deref())
            || !contains("levels", level.as_deref())
        {
            return Err(STALE);
        }
    }
    sqlx::query("insert into private.progress_set_policy(run_id,version,attendance_percent,assignment_id,competency_pin,
 competency_id,minimum_level_id,lecturer_verification,target_at,created_by)
 values($1::text::uuid,$2,$3,$4::text::uuid,$5,$6::text::uuid,$7::text::uuid,$8,$9::text::timestamptz,auth.uid())")
 .bind(run).bind(revision).bind(percent).bind(assignment).bind(pin).bind(competency).bind(level).bind(require).bind(target)
 .execute(db).await?;
    Ok(())
}
pub(super) async fn change(db: &mut PgConnection, input: Change) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    let action = input.p_action.as_str();
    let p = &input.p_payload;
    let expected = input.p_expected_version;
    let ctx = context(db, &run, None).await?;
    if !ctx.try_get::<bool, _>("writable")? {
        return Err(DENIED);
    }
    lock(db, ctx.try_get("internal")?, false).await?;
    let fields: &[&str] = match action {
        "publish" => &[
            "attendance_percent",
            "assignment_id",
            "competency_pin",
            "competency_id",
            "minimum_level_id",
            "lecturer_verification",
            "target_at",
        ],
        "pin" => &["user_id", "policy_version"],
        "verify" => &["user_id", "policy_version", "accepted", "reason"],
        "exception" => &[
            "user_id",
            "policy_version",
            "accepted",
            "reason",
            "requirement",
        ],
        _ => return Err(BAD),
    };
    if expected < 0
        || p.as_object().is_none_or(|o| {
            o.len() != fields.len() || !fields.iter().all(|key| o.contains_key(*key))
        })
    {
        return Err(BAD);
    }
    let encoded = p.to_string();
    if encoded.len() > 4096 || encoded.contains("\\u0000") {
        return Err(BAD);
    }
    crate::invoice_repository::canonical::jsonb(p, 4096).ok_or(BAD)?;
    if action != "verify" && !ctx.try_get::<bool, _>("manager")? {
        return Err(DENIED);
    }
    let head = crate::invoice_repository::ordered_rows::latest(
        db,
        sqlx::query("select version from private.progress_policies where version is not null"),
        "version",
    )
    .await?
    .map(|row| row.try_get::<i32, _>("version"))
    .transpose()?
    .unwrap_or_default();
    let mut learner = None;
    let mut requirement = None;
    let revision;
    if action == "publish" {
        if head != expected {
            return Err(STALE);
        }
        revision = head.checked_add(1).ok_or(STALE)?;
        publish(db, &run, p, revision).await?;
    } else {
        let user = optional_id(&p["user_id"])?.ok_or(DENIED)?;
        if user == text(&ctx, "actor")? {
            return Err(DENIED);
        }
        sqlx::query("select set_config('luminovia.progress_user',$1,true)")
            .bind(&user)
            .execute(&mut *db)
            .await?;
        sqlx::query("select user_id from private.progress_set_member for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        let current = sqlx::query_scalar::<_, Option<i32>>(
            "select course_completion_policy_version from private.progress_set_enrolment for update",
        ).fetch_optional(&mut *db).await?.ok_or(DENIED)?.unwrap_or_default();
        if sqlx::query("select user_id from private.progress_certificates where revoked_at is null")
            .fetch_optional(&mut *db)
            .await?
            .is_some()
        {
            return Err(STALE);
        }
        let requested = if p["policy_version"].is_null() {
            return Err(STALE);
        } else {
            number(&p["policy_version"])?
        };
        if action == "pin" {
            if head == 0 || current != expected || requested != head {
                return Err(STALE);
            }
            if current == head {
                return Ok(json!(head));
            }
            let change = sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_PROGRESS_SET_PIN,
            )
            .bind(head)
            .execute(&mut *db)
            .await?;
            if change.rows_affected() != 1 {
                return Err(STALE);
            }
            revision = head;
        } else {
            let kind = if action == "verify" {
                "verification"
            } else {
                match p["requirement"].as_str() {
                    Some("assignment") => "assignment",
                    Some("competency") => "competency",
                    _ => return Err(BAD),
                }
            };
            if current == 0 || current != requested {
                return Err(STALE);
            }
            let rules = policy(db, Some(current)).await?;
            let required = match kind {
                "verification" => rules["lecturer_verification"] == true,
                "assignment" => !rules["assignment_id"].is_null(),
                _ => !rules["competency_pin"].is_null(),
            };
            if !required {
                return Err(STALE);
            }
            let accepted = p["accepted"].as_bool().ok_or(BAD)?;
            let reason = p["reason"].as_str().ok_or(BAD)?.trim_matches(' ');
            if !(3..=500).contains(&reason.chars().count()) {
                return Err(BAD);
            }
            let latest = crate::invoice_repository::ordered_rows::latest(
                db,
                sqlx::query("select revision from private.progress_decisions where policy_version=$1 and requirement=$2 and revision is not null")
                    .bind(current).bind(kind),
                "revision",
            ).await?.map(|row| row.try_get::<i32, _>("revision")).transpose()?.unwrap_or_default();
            if latest != expected {
                return Err(STALE);
            }
            revision = latest.checked_add(1).ok_or(STALE)?;
            sqlx::query("insert into private.progress_set_verification(run_id,user_id,policy_version,requirement,revision,accepted,reason,actor_id)
 values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,$7,auth.uid())")
 .bind(&run).bind(&user).bind(current).bind(kind).bind(revision).bind(accepted).bind(reason).execute(&mut *db).await?;
            requirement = Some(kind);
        }
        learner = Some(user);
    }
    let details = json!({"learner":learner,"revision":revision,"requirement":requirement});
    crate::invoice_repository::journal_dao::PROGRESS_SET_AUDIT
        .record(
            db,
            format!("course_completion_policy.{action}"),
            run,
            &details,
        )
        .await?;
    Ok(json!(revision))
}
