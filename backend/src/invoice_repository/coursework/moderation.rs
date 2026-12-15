use super::*;
use md5::{Digest, Md5};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_run_id: String,
    p_action: String,
    p_payload: Value,
}

pub(super) async fn execute(db: &mut PgConnection, mut p: Input) -> Result<Value> {
    let action = p.p_action.as_str();
    let v = &mut p.p_payload;
    let round = v
        .as_object_mut()
        .ok_or(BAD)?
        .remove("round")
        .map(|r| number(&r, 1, 999999999))
        .transpose()?
        .unwrap_or(1);
    let required = match action {
        "open" => None,
        "entry" | "withdraw" | "approve_entry" | "start" => Some("collecting"),
        "feedback" | "approve_feedback" | "release" => Some("reviewing"),
        "resolve" | "dispute" => Some("released"),
        _ => return Err(BAD),
    };
    let staff = matches!(
        action,
        "open" | "approve_entry" | "start" | "approve_feedback" | "release" | "resolve"
    );
    let s = Scope::load(db, &p.p_run_id, true).await?;
    if staff {
        if !s.staff {
            return Err(DENIED);
        }
    } else {
        if !s.learner {
            return Err(DENIED);
        }
        subject(db, &s.actor).await?;
    }
    setting(db, "round", &round.to_string()).await?;
    if let Some(stage) = required {
        let current=sqlx::query("select stage,scoring_rubric::text from private.coursework_rounds where round_number=$1")
            .bind(round).fetch_optional(&mut *db).await?.ok_or(STALE)?;
        if text(&current, "stage")? != stage {
            return Err(STALE);
        }
        match action {
            "entry" | "withdraw" | "approve_entry" => entry(db, &s, action, v, round).await?,
            "start" | "release" => {
                fields(v, &[])?;
                advance(db, &s, round, action == "start").await?;
            }
            _ => feedback(db, action, v, data(&current, "scoring_rubric")?).await?,
        }
    } else {
        open(db, &s, round, v).await?;
    }
    if staff {
        audit(db, &format!("course.peer_feedback.{action}"), &s.run, None).await?;
    }
    Ok(json!(true))
}
async fn open(db: &mut PgConnection, s: &Scope, round: i32, v: &Value) -> Result<()> {
    let last = super::super::ordered_rows::latest(
        db,
        sqlx::query("select round_number::int,stage from private.coursework_rounds"),
        "round_number",
    )
    .await?;
    let last = last
        .map(|row| {
            Ok::<_, sqlx::Error>((
                row.try_get::<i32, _>("round_number")?,
                row.try_get::<String, _>("stage")?,
            ))
        })
        .transpose()?;
    if Some(round) != last.as_ref().map_or(Some(1), |r| r.0.checked_add(1))
        || last.is_some_and(|r| r.1 != "released")
    {
        return Err(STALE);
    }
    fields(
        v,
        &["body", "assignment_id", "assignment_version", "scored"],
    )?;
    let prompt = string(v, "body", 3, 1000)?;
    let mut snapshot = None;
    let mut scoring = None;
    if ["assignment_id", "assignment_version", "scored"]
        .iter()
        .any(|k| v.get(*k).is_some())
    {
        let key = value_id(v, "assignment_id")?;
        let version = number(&v["assignment_version"], 1, 999999999)?;
        let scored = v
            .get("scored")
            .map(|x| x.as_bool().ok_or(BAD))
            .transpose()?
            .unwrap_or(false);
        sqlx::query("select id from private.cw_peer_assignment where id=$1::text::uuid for share")
            .bind(&key)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(STALE)?;
        let r=sqlx::query("select title,rubric::text from private.coursework_definitions where id=$1::text::uuid and version=$2 and published_version=version")
            .bind(key).bind(version).fetch_optional(&mut *db).await?.ok_or(STALE)?;
        let rubric = data(&r, "rubric")?;
        let criteria = rubric
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .map(|x| &x["label"])
            .collect::<Vec<_>>();
        snapshot = Some(
            json!({"title":text(&r,"title")?,"version":version,"criteria":criteria}).to_string(),
        );
        if scored {
            scoring = Some(rubric.to_string())
        }
    }
    sqlx::query("insert into private.cw_peer_rounds(run_id,round_number,prompt,assignment_rubric,scoring_rubric)
        values($1::text::uuid,$2,$3,$4::text::jsonb,$5::text::jsonb)").bind(&s.run).bind(round).bind(prompt).bind(snapshot).bind(scoring).execute(db).await?;
    Ok(())
}
async fn entry(
    db: &mut PgConnection,
    s: &Scope,
    action: &str,
    v: &Value,
    round: i32,
) -> Result<()> {
    let revision = number(&v["revision"], 0, 999999999)?;
    if action == "approve_entry" {
        fields(v, &["id", "revision"])?;
        let key = value_id(v, "id")?;
        sqlx::query("select id from private.coursework_entries where id=$1::text::uuid and (attachment_version is null or mime_type is not null)")
            .bind(&key).fetch_optional(&mut *db).await?.ok_or(STALE)?;
        let changed=sqlx::query("update private.cw_peer_approve set approved=true where id=$1::text::uuid and revision=$2")
            .bind(key).bind(revision).execute(db).await?;
        if changed.rows_affected() != 1 {
            return Err(STALE);
        }
        return Ok(());
    }
    let previous: Option<(i32, Option<String>)> = sqlx::query_as(
        "select revision,attachment_version::text from private.cw_peer_own for update",
    )
    .fetch_optional(&mut *db)
    .await?;
    if previous.as_ref().map_or(0, |r| r.0) != revision {
        return Err(STALE);
    }
    if action == "withdraw" {
        fields(v, &["revision"])?;
        sqlx::query("delete from private.cw_peer_own")
            .execute(db)
            .await?;
        return Ok(());
    }
    fields(v, &["body", "revision", "attachment_version"])?;
    let body = string(v, "body", 3, 2000)?;
    let attachment = match v.get("attachment_version") {
        Some(Value::Null) => None,
        Some(Value::String(k)) => Some(id(k)?),
        None => previous.as_ref().and_then(|r| r.1.clone()),
        _ => return Err(BAD),
    };
    if let Some(file) = &attachment {
        sqlx::query("select id from private.cw_peer_attachment where id=$1::text::uuid")
            .bind(file)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    if previous.is_none() {
        if crate::invoice_repository::quota::reached(
            db,
            sqlx::query("select 1 from private.cw_peer_capacity limit 1 offset $1"),
            60,
        )
        .await?
        {
            return Err(BAD);
        }
        sqlx::query(
            "insert into private.cw_peer_own(run_id,round_number,user_id,body,attachment_version)
            values($1::text::uuid,$2,auth.uid(),$3,$4::text::uuid)",
        )
        .bind(&s.run)
        .bind(round)
        .bind(body)
        .bind(attachment)
        .execute(db)
        .await?;
    } else {
        let changed=sqlx::query("update private.cw_peer_own set body=$1,attachment_version=$2::text::uuid,approved=false,revision=$3 where revision=$4")
            .bind(body).bind(attachment).bind(revision+1).bind(revision).execute(db).await?;
        if changed.rows_affected() != 1 {
            return Err(STALE);
        }
    }
    Ok(())
}
async fn advance(db: &mut PgConnection, s: &Scope, round: i32, start: bool) -> Result<()> {
    let stage = if start {
        let mut ids: Vec<String> = sqlx::query_scalar(
            "select id::text from private.coursework_entries where approved limit 61",
        )
        .fetch_all(&mut *db)
        .await?;
        if !(3..=60).contains(&ids.len()) {
            return Err(BAD);
        }
        // Preserve the established deterministic ring. This hash is used
        // only for ordering, never authentication or access control.
        ids.sort_by_cached_key(|key| {
            (
                Md5::digest(format!("{}:{key}", s.run)).to_vec(),
                key.clone(),
            )
        });
        let mut authors = ids.clone();
        authors.rotate_left(1);
        sqlx::query("insert into private.cw_peer_matches(run_id,round_number,reviewer_entry,author_entry)
            select $1::text::uuid,$2,p.reviewer,p.author from unnest($3::text[]::uuid[],$4::text[]::uuid[]) p(reviewer,author)")
            .bind(&s.run).bind(round).bind(ids).bind(authors).execute(&mut *db).await?;
        "reviewing"
    } else {
        sqlx::query("select id from private.coursework_moderation where approved limit 1")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
        "released"
    };
    let changed = sqlx::query("update private.cw_peer_rounds set stage=$1")
        .bind(stage)
        .execute(db)
        .await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    Ok(())
}
async fn feedback(db: &mut PgConnection, action: &str, v: &Value, rubric: Value) -> Result<()> {
    let changed = match action {
        "approve_feedback" => {
            fields(v, &["id"])?;
            sqlx::query("update private.cw_peer_matches set approved=true where id=$1::text::uuid and feedback is not null")
                .bind(value_id(v,"id")?).execute(db).await?
        }
        "resolve" => {
            fields(v, &["id", "keep", "body"])?;
            sqlx::query("update private.cw_peer_matches set approved=$1,resolution=$2 where id=$3::text::uuid and dispute is not null and resolution is null")
                .bind(v["keep"].as_bool().ok_or(BAD)?).bind(string(v,"body",3,1000)?).bind(value_id(v,"id")?).execute(db).await?
        }
        "feedback" => {
            fields(v, &["body", "scores"])?;
            let body = string(v, "body", 3, 2000)?;
            let marks = if rubric.is_null() {
                if v.get("scores").is_some() {
                    return Err(BAD);
                }
                None
            } else {
                scores(&rubric, &v["scores"])?;
                Some(v["scores"].to_string())
            };
            sqlx::query("update private.cw_peer_outgoing set feedback=$1,scores=$2::text::jsonb where feedback is null or (feedback=$1 and scores is not distinct from $2::text::jsonb)")
                .bind(body).bind(marks).execute(db).await?
        }
        "dispute" => {
            fields(v, &["body"])?;
            sqlx::query("update private.cw_peer_incoming set dispute=$1 where approved and resolution is null and (dispute is null or dispute=$1)")
                .bind(string(v,"body",3,1000)?).execute(db).await?
        }
        _ => return Err(BAD),
    };
    if changed.rows_affected() != 1 {
        return Err(DENIED);
    }
    Ok(())
}
