use super::*;
fn limit() -> i32 {
    20
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_run_id: String,
    #[serde(default)]
    p_offset: i32,
    #[serde(default = "limit")]
    p_limit: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    p_run_id: String,
    p_user_id: Option<String>,
    p_before_revision: Option<i32>,
    #[serde(default = "limit")]
    p_limit: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Course {
    p_run_id: String,
}

pub(super) fn mark(scheme: &str, bands: &Value, score: i32) -> Result<Value> {
    if scheme == "percentage" {
        return Ok(json!({"grade_percent":score,"grade_label":null}));
    }
    let mut minimum = None;
    let mut label = Value::Null;
    for band in array(bands)? {
        let threshold = band["minimum"].as_i64().ok_or(INVALID)?;
        if threshold <= i64::from(score) && minimum.is_none_or(|m| threshold > m) {
            minimum = Some(threshold);
            label = band["label"].clone();
        }
    }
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
    let mut rows=sqlx::query("select distinct on(g.user_id) g.user_id::text,revision::int,attempt_id::text,quiz_version::int,source_score::int,source_passed,policy_version::int,grade_percent::int,grade_label,corrected,created_at::text,reason
 from private.grading_revisions g where g.user_id=any($1::text[]::uuid[]) order by g.user_id,g.revision desc").bind(users).fetch(db);
    let mut latest = HashMap::with_capacity(users.len());
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        latest.insert(text(&row, "user_id")?, grade(&row, staff)?);
    }
    Ok(latest)
}
// Assessor-only projection. Keep just one candidate per learner as rows
// arrive. Highest score wins, then newest submission, then lowest UUID.
async fn attempts(db: &mut PgConnection, users: &[String]) -> Result<HashMap<String, PgRow>> {
    let mut best = HashMap::new();
    if !users.is_empty() {
        let mut rows = sqlx::query(
            "select user_id::text,id::text,quiz_version::int,score::int,passed,created_at::text
             from private.grading_attempts where user_id=any($1::text[]::uuid[])",
        )
        .bind(users)
        .fetch(db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let row = row?;
            let user = text(&row, "user_id")?;
            let rank = (
                int(&row, "score")?,
                crate::invoice_repository::period::stamp(row.try_get("created_at")?)?,
                std::cmp::Reverse(text(&row, "id")?),
            );
            if best.get(&user).is_none_or(|(current, _)| current < &rank) {
                best.insert(user, (rank, row));
            }
        }
    }
    Ok(best
        .into_iter()
        .map(|(user, (_, row))| (user, row))
        .collect())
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
        if let Some(r)=sqlx::query("select version::int,scheme,bands::text,created_at::text from private.grading_policies order by version desc limit 1").fetch_optional(&mut *db).await?{
 policy=json!({"version":int(&r,"version")?,"scheme":text(&r,"scheme")?,"bands":parse(&text(&r,"bands")?)?,"created_at":time(&r,"created_at")?});
 }
        {
            let mut rows = sqlx::query("select 1 from private.grading_people").fetch(&mut *db);
            while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
                row?;
                total += 1;
            }
        }
        let people:Vec<(String,String,String)>=sqlx::query_as("select user_id::text,display_name,status::text from private.grading_people p order by display_name,p.user_id limit $1 offset $2")
 .bind(q.p_limit).bind(q.p_offset).fetch_all(&mut *db).await?;
        let users: Vec<_> = people.iter().map(|(id, _, _)| id.clone()).collect();
        let mut grades = latest(db, &users, true).await?;
        let mut best = attempts(db, &users).await?;
        for (user, name, status) in people {
            let (attempt, preview) = best
                .remove(&user)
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
    let mut rows=sqlx::query("select revision::int,attempt_id::text,quiz_version::int,source_score::int,source_passed,policy_version::int,grade_percent::int,grade_label,corrected,created_at::text,reason
 from private.grading_revisions where user_id=$1::text::uuid and ($2::int is null or revision<$2) order by revision desc limit $3")
 .bind(user).bind(q.p_before_revision).bind(q.p_limit+1).fetch_all(db).await?;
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
    let rows=sqlx::query("select p.user_id::text,p.display_name,g.revision::int,g.attempt_id::text,g.quiz_version::int,g.source_score::int,g.source_passed,g.policy_version::int,g.grade_percent::int,g.grade_label,g.corrected,g.created_at::text
 from private.grading_people p join lateral(select * from private.grading_revisions where user_id=p.user_id order by revision desc limit 1) g on true
 order by p.display_name,p.user_id limit 5001").fetch_all(db).await?;
    if rows.len() > 5000 {
        return Err(BAD);
    }
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(json!({"user_id":text(&row,"user_id")?,"name":text(&row,"display_name")?,"grade":grade(&row,false)?}));
    }
    Ok(Value::Array(out))
}
