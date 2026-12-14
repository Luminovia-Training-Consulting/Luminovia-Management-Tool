use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Draft {
    p_request_id: String,
    p_organisation_id: String,
    p_template_id: Option<String>,
    p_template_title: Option<String>,
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ActionInput {
    p_run_id: String,
    p_action: String,
    p_payload: Value,
    #[serde(default)]
    p_expected_version: i32,
}
async fn actor(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select singleton from private.package_academy_installation for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.package_academy_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.package_academy_roles order by role for share")
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn draft(db: &mut PgConnection, p: Draft) -> Result<Value> {
    actor(db).await?;
    sqlx::query("select manager from private.editor_actor where manager")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let key = id(&p.p_request_id)?;
    let org = id(&p.p_organisation_id)?;
    let template = p.p_template_id.as_deref().map(id).transpose()?;
    let title = p.p_template_title.as_deref().map(|s| s.trim_matches(' '));
    ensure(
        template.is_none() != title.is_none()
            && title.is_none_or(|s| (1..=200).contains(&s.chars().count()) && !s.contains('\0')),
    )?;
    let mut payload = p.p_payload;
    exact(
        &payload,
        &["time_zone", "delivery_type", "venue", "sessions"],
    )?;
    ensure(
        jiff::tz::TimeZone::get(string(&payload["time_zone"])?).is_ok()
            && matches!(string(&payload["delivery_type"])?, "online" | "onsite")
            && string(&payload["venue"])?.chars().count() <= 500,
    )?;
    let sessions = payload["sessions"].as_array().ok_or(BAD)?;
    ensure((1..=60).contains(&sessions.len()))?;
    for slot in sessions {
        exact(slot, &["starts_at", "ends_at"])?;
        string(&slot["starts_at"])?;
        string(&slot["ends_at"])?;
    }
    let fingerprint = digest(json!([org, template, title, payload]));
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('academy-course-draft:'||auth.uid()::text||':'||$1::text,0))").bind(&key).execute(&mut *db).await?;
    let prior:Option<(Vec<u8>,String)>=sqlx::query_as("select request_digest,run_id::text from private.package_academy_drafts where request_id=$1::text::uuid").bind(&key).fetch_optional(&mut *db).await?;
    if let Some((hash, course)) = prior {
        if hash != fingerprint {
            return Err(CONFLICT);
        }
        let current:String=sqlx::query_scalar("select template_id::text from private.editor_runs where id=$1::text::uuid and archived_at is null and organisation_id in(select id from private.editor_companies)").bind(&course).fetch_optional(db).await?.ok_or(CONFLICT)?;
        return Ok(json!({"course_run_id":course,"template_id":current}));
    }
    sqlx::query(
        "select id from private.package_academy_companies where id=$1::text::uuid for share",
    )
    .bind(&org)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    let selected = match template {
        Some(id) => id,
        None => editor::create_record(db, true, json!({"title":title})).await?,
    };
    payload["organisation_id"] = json!(org);
    payload["template_id"] = json!(selected);
    let course = editor::create_record(db, false, payload).await?;
    sqlx::query("insert into private.package_academy_drafts(actor_id,request_id,request_digest,run_id) values(auth.uid(),$1::text::uuid,$2,$3::text::uuid)").bind(key).bind(fingerprint).bind(&course).execute(db).await?;
    Ok(json!({"course_run_id":course,"template_id":selected}))
}
fn fields(kind: &str) -> Result<&'static [&'static str]> {
    Ok(match kind {
        "feedback" => &["rating", "comment"],
        "gradebook_policy" => &["scheme", "bands"],
        "gradebook_publish" => &["user_id", "attempt_id", "expected_revision", "reason"],
        "gradebook_correct" => &["user_id", "grade_value", "expected_revision", "reason"],
        "resource_acknowledge" => &["id"],
        "preparation_create" => &["request_id", "label", "client_visible"],
        "preparation_toggle" => &["id", "done"],
        "notebook" => &["body"],
        "quiz_config" => &["questions", "published", "pass_percent", "max_attempts"],
        "quiz_attempt" => &["answers", "request_id"],
        "completion_issue" => &[],
        "completion_revoke" => &["id", "reason"],
        _ => return Err(BAD),
    })
}
pub(super) async fn action(db: &mut PgConnection, p: ActionInput) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let kind = p.p_action.as_str();
    let mut payload = p.p_payload;
    exact(&payload, fields(kind)?)?;
    ensure(p.p_expected_version >= 0 && !payload.to_string().contains("\\u0000"))?;
    actor(db).await?;
    sqlx::query("select set_config('luminovia.workspace_run',$1,true),set_config('luminovia.ws_action',$2,true)").bind(&run).bind(kind).execute(&mut *db).await?;
    sqlx::query("select id from private.ws_lock_run for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.ws_lock_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select user_id from private.package_academy_members for share")
        .execute(&mut *db)
        .await?;
    sqlx::query("select user_id from private.package_academy_enrolled for share")
        .execute(&mut *db)
        .await?;
    sqlx::query("select organisation_id from private.ws_lock_membership for share")
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.ws_lock_claims order by id for share")
        .execute(&mut *db)
        .await?;
    let raw:String=sqlx::query_scalar("select to_jsonb(c)::text from private.ws_course_scope c where not internal and standard and writable").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let scope = decode(&raw)?;
    if scope["premium"] != true
        && !matches!(
            kind,
            "feedback"
                | "notebook"
                | "resource_acknowledge"
                | "preparation_create"
                | "preparation_toggle"
        )
    {
        return Err(DENIED);
    }
    if kind == "preparation_create" {
        ensure(p.p_expected_version == 0)?;
        if scope["manager"] != true {
            return Err(DENIED);
        }
        let key = id(string(&payload["request_id"])?)?;
        payload.as_object_mut().ok_or(BAD)?.remove("request_id");
        let fingerprint = digest(payload.clone());
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('academy-preparation:'||auth.uid()::text||':'||$1::text,0))").bind(&key).execute(&mut *db).await?;
        let prior:Option<(String,Vec<u8>,String)>=sqlx::query_as("select course_id::text,digest,item_id::text from private.package_academy_preparation where request_id=$1::text::uuid").bind(&key).fetch_optional(&mut *db).await?;
        if let Some((course, hash, item)) = prior {
            if course != run || fingerprint != hash {
                return Err(CONFLICT);
            }
            return Ok(json!({"id":item,"saved":true}));
        }
        let result = workspace::action::apply(db, &run, kind, &payload, 0, scope).await?;
        sqlx::query("insert into private.package_academy_preparation(actor_id,request_id,course_id,item_id,digest) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3::text::uuid,$4)").bind(key).bind(run).bind(string(&result["id"])?).bind(fingerprint).execute(db).await?;
        return Ok(result);
    }
    let result =
        workspace::action::apply(db, &run, kind, &payload, p.p_expected_version, scope).await?;
    if kind == "completion_issue" {
        Ok(json!({"id":result["id"]}))
    } else {
        Ok(result)
    }
}
