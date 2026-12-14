use super::*;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Members {
    p_deployment: String,
    p_token: String,
    p_role: Option<String>,
    p_after: Option<String>,
    p_limit: usize,
    p_link: Option<String>,
}
pub async fn lti_course_memberships(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let s: Members = arguments(body).ok_or(BAD)?;
    if s.p_link.is_some() {
        return Err(BAD);
    }
    memberships(tx, installation, s).await
}
pub async fn lti_resource_memberships(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    memberships(tx, installation, arguments(body).ok_or(BAD)?).await
}
async fn memberships(db: &mut PgConnection, installation: &str, s: Members) -> Result<Value> {
    let role = s.p_role.as_deref();
    if !matches!(role, None | Some("Learner" | "Instructor")) || !(1..=200).contains(&s.p_limit) {
        return Err(BAD);
    }
    let after = s.p_after.as_deref().map(id).transpose()?;
    scope(
        db,
        installation,
        "roster",
        Some(&s.p_deployment),
        Some(&s.p_token),
        None,
    )
    .await?;
    let t = tool(db).await?;
    let deployment = text(&t, "id")?;
    let mut roster = BTreeMap::<String, (bool, bool)>::new();
    for u in sqlx::query_scalar::<_, String>("select user_id::text from private.lw_learners")
        .fetch_all(&mut *db)
        .await?
    {
        roster.entry(u).or_default().0 = true;
    }
    for u in sqlx::query_scalar::<_, String>("select user_id::text from private.lw_teachers")
        .fetch_all(&mut *db)
        .await?
    {
        roster.entry(u).or_default().1 = true;
    }
    roster.retain(|_, (learner, teacher)| {
        (*learner && role != Some("Instructor")) || (*teacher && role != Some("Learner"))
    });
    let people = roster.keys().cloned().collect::<Vec<_>>();
    sqlx::query("insert into private.lw_new_subjects(registration_id,user_id) select $1::text::uuid,u::uuid from unnest($2::text[]) u on conflict(registration_id,user_id) do nothing")
        .bind(deployment).bind(&people).execute(&mut *db).await?;
    let rows=sqlx::query("select user_id::text,subject_id::text from private.lw_subjects where user_id=any($1::text[]::uuid[])
        and ($2::text is null or subject_id>$2::text::uuid) order by subject_id limit $3")
        .bind(people).bind(after).bind(s.p_limit as i64+1).fetch_all(&mut *db).await?;
    let mut members = vec![];
    for r in rows {
        let &(learner, teacher) = roster.get(text(&r, "user_id")?).ok_or(INVALID)?;
        let mut roles = vec![];
        if teacher {
            roles.push("http://purl.imsglobal.org/vocab/lis/v2/membership#Instructor")
        }
        if learner {
            roles.push("http://purl.imsglobal.org/vocab/lis/v2/membership#Learner")
        }
        members.push(json!({"user_id":text(&r,"subject_id")?,"roles":roles,"status":"Active"}));
    }
    let mut result = json!({"context_id":text(&t,"context_id")?,"members":members});
    if let Some(link) = s
        .p_link
        .as_deref()
        .map(id)
        .transpose()?
        .filter(|l| l != deployment)
    {
        let Some(row)=sqlx::query("select custom::text,target_uri from private.lw_links where id=$1::text::uuid for share").bind(link).fetch_optional(&mut *db).await? else{return Ok(Value::Null)};
        let base = origin(text(&t, "target_uri")?);
        if base.is_none() || origin(text(&row, "target_uri")?) != base {
            return Ok(Value::Null);
        }
        result["resource_custom"] = parse(text(&row, "custom")?)?;
    }
    tool(db).await?;
    Ok(result)
}
