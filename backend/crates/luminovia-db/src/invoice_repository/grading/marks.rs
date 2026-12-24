use super::*;
mod wire_read_dao;
fn limit() -> i32 {
    20
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseGradebookInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_run_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_offset: i32,
    #[serde(default = "limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_limit: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseGradebookHistoryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct History {
    p_run_id: String,
    p_user_id: Option<String>,
    p_before_revision: Option<i32>,
    #[serde(default = "limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_limit: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseGradebookExportInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Course {
    p_run_id: String,
}

pub(super) fn mark(scheme: &str, bands: &Value, score: i32) -> Result<Value> {
    if scheme == "percentage" {
        return Ok(json!({"grade_percent":score,"grade_label":null}));
    }
    let label = quiz::label(bands, score)?;
    Ok(json!({"grade_percent":null,"grade_label":label}))
}
fn grade(r: &PgRow, staff: bool) -> Result<Value> {
    let mut data = json!({"revision":int(r,"revision")?,"attempt_id":text(r,"attempt_id")?,
 "quiz_version":int(r,"quiz_version")?,"score":int(r,"source_score")?,"passed":flag(r,"source_passed")?,
 "policy_version":int(r,"policy_version")?,"grade_percent":r.try_get::<Option<i32>,_>("grade_percent")?,
 "grade_label":optional(r,"grade_label")?,"corrected":flag(r,"corrected")?,"published_at":time(r,"created_at")?});
    if staff {
        data["reason"] = json!(optional(r, "reason")?)
    }
    Ok(data)
}
async fn latest(
    db: &mut PgConnection,
    users: &[String],
    staff: bool,
) -> Result<HashMap<String, Value>> {
    let rows = dao::latest(db, users).await?;
    let mut latest = HashMap::with_capacity(users.len());
    for row in rows {
        latest.insert(text(&row, "user_id")?, grade(&row, staff)?);
    }
    Ok(latest)
}
async fn attempts(db: &mut PgConnection, users: &[String]) -> Result<HashMap<String, quiz::Best>> {
    let mut best = HashMap::<String, quiz::Best>::with_capacity(users.len());
    if !users.is_empty() {
        wire_read_dao::attempts(db, users, |row| {
            let user = text(&row, "user_id")?;
            best.entry(user).or_default().consider(row)
        })
        .await?;
    }
    Ok(best)
}

fn render_attempt(row: &PgRow, policy: &Value) -> Result<(Value, Value)> {
    let score = int(row, "score")?;
    let attempt = json!({
        "id":text(row,"id")?, "quiz_version":int(row,"quiz_version")?,
        "score":score,"passed":flag(row,"passed")?,"created_at":time(row,"created_at")?,
    });
    let preview = if policy.is_null() {
        Value::Null
    } else {
        mark(
            policy["scheme"].as_str().ok_or(INVALID)?,
            &policy["bands"],
            score,
        )?
    };
    Ok((attempt, preview))
}

pub(super) async fn page(db: &mut PgConnection, q: Page) -> Result<Value> {
    if q.p_offset < 0 || !(1..=100).contains(&q.p_limit) {
        return Err(BAD);
    }
    let ctx = Context::load(db, &q.p_run_id).await?;
    let mut policy = Value::Null;
    let mut own = Value::Null;
    let mut learners = Vec::new();
    let mut total = 0i64;
    if ctx.staff {
        let version = dao::policy(db).await?;
        if let Some(version) = version {
            let r = wire_read_dao::policy(db, version).await?.ok_or(INVALID)?;
            policy = json!({"version":int(&r,"version")?,"scheme":text(&r,"scheme")?,"bands":parse(&text(&r,"bands")?)?,"created_at":time(&r,"created_at")?});
        }
        total = wire_read_dao::people_count(db).await?;
        let people = dao::people(db, q.p_limit, q.p_offset).await?;
        let users: Vec<_> = people.iter().map(|(id, _, _)| id.clone()).collect();
        let mut grades = latest(db, &users, true).await?;
        let mut best = attempts(db, &users).await?;
        for (user, name, status) in people {
            let (attempt, preview) = best
                .remove(&user)
                .and_then(quiz::Best::winner)
                .as_ref()
                .map(|row| render_attempt(row, &policy))
                .transpose()?
                .unwrap_or_default();
            learners.push(json!({"user_id":user,"name":name,"status":status,"best_attempt":attempt,"preview":preview,"grade":grades.remove(&user)}));
        }
    } else {
        own = latest(db, std::slice::from_ref(&ctx.actor), false)
            .await?
            .remove(&ctx.actor)
            .unwrap_or_default();
    }
    Ok(
        json!({"can_manage":ctx.manage,"policy":policy,"learners":learners,"own_grade":own,"total":total,"offset":q.p_offset,"limit":q.p_limit}),
    )
}
pub(super) async fn history(db: &mut PgConnection, q: History) -> Result<Value> {
    if !(1..=100).contains(&q.p_limit) || q.p_before_revision.is_some_and(|r| r < 1) {
        return Err(BAD);
    }
    let ctx = Context::load(db, &q.p_run_id).await?;
    let user = q
        .p_user_id
        .as_deref()
        .map(id)
        .transpose()?
        .unwrap_or_else(|| ctx.actor.clone());
    ctx.subject(db, &user).await?;
    let mut rows = dao::history(db, &user, q.p_before_revision, q.p_limit + 1).await?;
    let more = rows.len() > q.p_limit as usize;
    rows.truncate(q.p_limit as usize);
    let revisions = rows
        .iter()
        .map(|r| grade(r, ctx.staff))
        .collect::<Result<Vec<_>>>()?;
    let next = revisions
        .last()
        .filter(|_| more)
        .map(|row| &row["revision"]);
    Ok(json!({"revisions":revisions,"next_before":next}))
}
pub(super) async fn export(db: &mut PgConnection, q: Course) -> Result<Value> {
    if !Context::load(db, &q.p_run_id).await?.staff {
        return Err(DENIED);
    }
    let rows = dao::export(db).await?;
    if rows.len() > 5000 {
        return Err(BAD);
    }
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(json!({"user_id":text(&row,"user_id")?,"name":text(&row,"display_name")?,"grade":grade(&row,false)?}));
    }
    Ok(Value::Array(out))
}
