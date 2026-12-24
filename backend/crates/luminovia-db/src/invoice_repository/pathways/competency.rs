mod wire_read_dao;
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    p_run_id: String,
    p_user_id: Option<String>,
    #[serde(default)]
    p_offset: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Command {
    p_run_id: String,
    p_action: String,
    p_expected_revision: i32,
    p_payload: Value,
}

async fn context(db: &mut PgConnection, run: &str) -> Result<PgRow> {
    local_context!(&mut *db, "path_course" => run).await?;
    crate::invoice_repository::projection_dao::paths_skills()
        .row_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn pin(db: &mut PgConnection) -> Result<(i32, Value)> {
    let Some(pin) = wire_read_dao::pin_revision(db).await? else {
        return Ok((0, Value::Null));
    };
    let r = wire_read_dao::pin(db, pin).await?;
    let Some(row) = r else {
        return Ok((0, Value::Null));
    };
    let n = row.try_get("revision")?;
    let Some(body) = optional(&row, "content")? else {
        return Ok((n, Value::Null));
    };
    Ok((
        n,
        json!({"id":text(&row,"framework_id")?,"revision":row.try_get::<i32,_>("framework_revision")?,"content":parse(&body)?}),
    ))
}
pub(super) fn find<'a>(content: &'a Value, field: &str, id: &str) -> Result<&'a Value> {
    content[field]
        .as_array()
        .and_then(|list| list.iter().find(|item| item["id"] == id))
        .ok_or(BAD)
}
pub(super) async fn read(db: &mut PgConnection, q: Query) -> Result<Value> {
    let run = id(&q.p_run_id)?;
    let ctx = context(db, &run).await?;
    let manager = flag(&ctx, "manager")?;
    let staff = flag(&ctx, "assessor")?;
    let writable = flag(&ctx, "writable")?;
    if q.p_offset < 0 {
        return Err(BAD);
    }
    let mut user = q.p_user_id.as_deref().map(id).transpose()?;
    if !staff {
        let own = text(&actor(db).await?, "id")?;
        if user.as_ref().is_some_and(|u| u != &own) {
            return Err(DENIED);
        }
        user = Some(own)
    }
    if let Some(person) = &user {
        scope(db, "", "", person).await?;
        crate::invoice_repository::row_dao::paths_subject()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let (revision, pinned) = pin(db).await?;
    let mut options = Vec::new();
    if manager {
        for row in wire_read_dao::options(db).await? {
            options.push(json!({"id":text(&row,"id")?,"revision":row.try_get::<i32,_>("revision")?,"archived":flag(&row,"archived")?,"content":parse(&text(&row,"content")?)?}));
        }
    }
    let mut current = json!({});
    let mut decisions = Vec::new();
    let mut assignments = Vec::new();
    let mut exam = Value::Null;
    if user.is_some() {
        if !pinned.is_null() {
            let rows = wire_read_dao::current_revisions(db, revision).await?;
            for row in rows {
                current[row.try_get::<String, _>(0)?] = json!(row.try_get::<i32, _>(1)?)
            }
            if staff && writable {
                assignments = assessments::assignments(db, None).await?;
                exam = assessments::exam(db).await?;
            }
        }
        let rows = wire_read_dao::decisions(db, q.p_offset as u64).await?;
        // The page is bounded to 51 decisions. Load each referenced immutable
        // framework revision once, under this read transaction's snapshot.
        let mut keys = HashSet::new();
        for row in &rows {
            keys.insert((
                text(row, "framework_id")?,
                row.try_get::<i32, _>("framework_revision")?,
            ));
        }
        let mut frameworks = HashMap::with_capacity(keys.len());
        if !keys.is_empty() {
            for (framework_id, framework_revision, body) in
                wire_read_dao::definitions(db, keys).await?
            {
                frameworks.insert((framework_id, framework_revision), parse(&body)?);
            }
        }
        for r in rows {
            let framework = (
                text(&r, "framework_id")?,
                r.try_get::<i32, _>("framework_revision")?,
            );
            let content = frameworks.get(&framework).ok_or(INVALID)?;
            let skill = text(&r, "competency_id")?;
            let level = text(&r, "level_id")?;
            let c = find(content, "competencies", &skill)?;
            let l = find(content, "levels", &level)?;
            let quiz = if let Some(key) = optional(&r, "quiz_id")? {
                json!({"id":key,"quiz_version":r.try_get::<i32,_>("quiz_version")?,"score":parse(&text(&r,"score")?)?})
            } else {
                Value::Null
            };
            decisions.push(json!({"pin_revision":r.try_get::<i32,_>("pin_revision")?,"revision":r.try_get::<i32,_>("revision")?,"competency_id":skill,"level_id":level,
 "code":c["code"],"competency_title":c["title"],"level_title":l["title"],"framework_title":content["title"],"evidence_note":text(&r,"evidence_note")?,"created_at":instant(&text(&r,"created_at")?)?,
 "assignment_evidence":snapshot(&r,"assignment_evidence")?,"text_exam_evidence":snapshot(&r,"text_exam_evidence")?,"quiz_evidence":quiz}));
        }
    }
    let more = decisions.len() > 50;
    decisions.truncate(50);
    Ok(
        json!({"can_manage":manager&&writable,"can_assess":staff&&writable,"assignment_options":assignments,"text_exam_option":exam,"pin_revision":revision,"pinned_framework":pinned,"frameworks":options,"decisions":decisions,"current_revisions":current,"has_more":more}),
    )
}
pub(super) fn snapshot(row: &PgRow, key: &str) -> Result<Value> {
    Ok(optional(row, key)?
        .as_deref()
        .map(parse)
        .transpose()?
        .unwrap_or(Value::Null))
}
pub(super) async fn write(db: &mut PgConnection, q: Command) -> Result<Value> {
    let run = id(&q.p_run_id)?;
    let action = q.p_action.as_str();
    let expected = q.p_expected_revision;
    if expected < 0
        || !matches!(
            action,
            "pin" | "assess" | "save_framework" | "archive_framework"
        )
        || !q.p_payload.is_object()
    {
        return Err(BAD);
    }
    let actor = enrol::write_actor(db).await?;
    let ctx = context(db, &run).await?;
    if !flag(&ctx, "assessor")? || (action != "assess" && !flag(&ctx, "manager")?) {
        return Err(DENIED);
    }
    let internal = text(&actor, "edition")? == "internal";
    if internal {
        crate::invoice_repository::row_dao::path_skill_course()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::path_lock_platform()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::path_skill_org()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::path_skill_premium()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    crate::invoice_repository::row_dao::path_lock_profile_on_id_by_id_actor_share()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::path_lock_role()
        .drain(&mut *db)
        .await?;
    if !internal {
        crate::invoice_repository::row_dao::path_skill_course()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::path_skill_org()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    crate::invoice_repository::row_dao::path_skill_claims()
        .drain(&mut *db)
        .await?;
    let data = &q.p_payload;
    match action {
        "assess" => assessments::decide(db, &run, data, expected).await,
        "pin" => frameworks::pin(db, &run, data, expected).await,
        _ => {
            frameworks::update(
                db,
                &text(&ctx, "organisation_id")?,
                data,
                expected,
                action == "archive_framework",
            )
            .await
        }
    }
}
