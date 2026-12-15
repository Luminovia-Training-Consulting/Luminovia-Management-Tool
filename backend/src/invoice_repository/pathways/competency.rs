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
    sqlx::query("select set_config('luminovia.path_course',$1,true)")
        .bind(run)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "select organisation_id::text,manager,assessor,writable,edition from private.paths_skills",
    )
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)
}
pub(super) async fn pin(db: &mut PgConnection) -> Result<(i32, Value)> {
    let Some(pin) = super::super::ordered_rows::number(
        db,
        sqlx::query("select revision::int from private.paths_pins"),
    )
    .await?
    else {
        return Ok((0, Value::Null));
    };
    let r=sqlx::query("select p.revision::int,p.framework_id::text,p.framework_revision::int,d.content::text from private.paths_pins p left join private.paths_definitions d on d.framework_id=p.framework_id and d.revision=p.framework_revision where p.revision=$1")
 .bind(pin).fetch_optional(db).await?;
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
        sqlx::query("select person from private.paths_subject")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let (revision, pinned) = pin(db).await?;
    let mut options = Vec::new();
    if manager {
        for row in sqlx::query("select h.id::text,h.revision::int,h.archived,d.content::text from private.paths_frameworks h join private.paths_definitions d on d.framework_id=h.id and d.revision=h.revision order by d.content->>'title',h.id").fetch_all(&mut *db).await?{
 options.push(json!({"id":text(&row,"id")?,"revision":row.try_get::<i32,_>("revision")?,"archived":flag(&row,"archived")?,"content":parse(&text(&row,"content")?)?}));
 }
    }
    let mut current = json!({});
    let mut decisions = Vec::new();
    let mut assignments = Vec::new();
    let mut exam = Value::Null;
    if user.is_some() {
        if !pinned.is_null() {
            let rows=super::super::ordered_rows::first(db,sqlx::query("select competency_id::text,revision::int from private.paths_decisions d where pin_revision=$1 order by d.competency_id,d.revision desc").bind(revision)).await?;
            for row in rows {
                current[row.try_get::<String, _>(0)?] = json!(row.try_get::<i32, _>(1)?)
            }
            if staff && writable {
                assignments = assessments::assignments(db, None).await?;
                exam = assessments::exam(db).await?;
            }
        }
        let rows=sqlx::query("select x.pin_revision::int,x.revision::int,x.competency_id::text,x.level_id::text,x.evidence_note,x.created_at::text,x.assignment_evidence::text,x.text_exam_evidence::text,x.quiz_id::text,x.quiz_version::int,x.score::text,p.framework_id::text,p.framework_revision::int
 from private.paths_decisions x join private.paths_pins p on p.revision=x.pin_revision
 join private.paths_definitions d on d.framework_id=p.framework_id and d.revision=p.framework_revision
 order by x.created_at desc,x.pin_revision desc,x.competency_id,x.revision desc limit 51 offset $1").bind(q.p_offset).fetch_all(&mut *db).await?;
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
            let (framework_ids, framework_revisions): (Vec<_>, Vec<_>) = keys.into_iter().unzip();
            for (framework_id, framework_revision, body) in
                sqlx::query_as::<_, (String, i32, String)>(
                    "select d.framework_id::text,d.revision::int,d.content::text
                 from private.paths_definitions d
                 join unnest($1::text[]::uuid[],$2::int[]) as wanted(framework_id,revision)
                   on wanted.framework_id=d.framework_id and wanted.revision=d.revision",
                )
                .bind(&framework_ids)
                .bind(&framework_revisions)
                .fetch_all(&mut *db)
                .await?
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
        sqlx::query("select id from private.path_skill_course for no key update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select singleton from private.path_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select id from private.path_skill_org for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select organisation_id from private.path_skill_premium for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.path_lock_profile where id=auth.uid() for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select user_id from private.path_lock_role where user_id=auth.uid() order by role for share").fetch_all(&mut *db).await?;
    if !internal {
        sqlx::query("select id from private.path_skill_course for no key update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select id from private.path_skill_org for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.path_skill_claims for share")
        .fetch_all(&mut *db)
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
