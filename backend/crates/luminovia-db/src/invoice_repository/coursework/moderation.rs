use super::*;
use md5::{Digest, Md5};
mod dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CoursePeerFeedbackActionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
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
        let current = dao::round(db, round).await?.ok_or(STALE)?;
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
    let last = dao::last(db).await?;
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
        crate::invoice_repository::row_dao::cw_peer_assignment(&key)
            .optional(&mut *db)
            .await?
            .ok_or(STALE)?;
        let r = dao::definition(db, &key, version).await?.ok_or(STALE)?;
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
    dao::open(db, &s.run, round, prompt, snapshot, scoring).await?;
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
        if !dao::eligible_entry(db, &key).await? || !dao::approve_entry(db, &key, revision).await? {
            return Err(STALE);
        }
        return Ok(());
    }
    let previous = dao::own(db).await?;
    if previous.as_ref().map_or(0, |r| r.0) != revision {
        return Err(STALE);
    }
    if action == "withdraw" {
        fields(v, &["revision"])?;
        dao::withdraw(db).await?;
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
        crate::invoice_repository::row_dao::cw_peer_attachment(file)
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    if previous.is_none() {
        if dao::at_capacity(db).await? {
            return Err(BAD);
        }
        dao::insert_entry(db, &s.run, round, body, attachment).await?;
    } else {
        if !dao::update_entry(db, body, attachment, revision).await? {
            return Err(STALE);
        }
    }
    Ok(())
}
async fn advance(db: &mut PgConnection, s: &Scope, round: i32, start: bool) -> Result<()> {
    let stage = if start {
        let mut ids = dao::approved(db).await?;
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
        dao::pairs(db, &s.run, round, ids, authors).await?;
        "reviewing"
    } else {
        if !dao::has_moderated(db).await? {
            return Err(BAD);
        }
        "released"
    };
    if !dao::stage(db, stage).await? {
        return Err(STALE);
    }
    Ok(())
}
async fn feedback(db: &mut PgConnection, action: &str, v: &Value, rubric: Value) -> Result<()> {
    let changed = match action {
        "approve_feedback" => {
            fields(v, &["id"])?;
            dao::approve_feedback(db, &value_id(v, "id")?).await?
        }
        "resolve" => {
            fields(v, &["id", "keep", "body"])?;
            dao::resolve(
                db,
                &value_id(v, "id")?,
                v["keep"].as_bool().ok_or(BAD)?,
                string(v, "body", 3, 1000)?,
            )
            .await?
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
            dao::feedback(db, body, marks).await?
        }
        "dispute" => {
            fields(v, &["body"])?;
            dao::dispute(db, string(v, "body", 3, 1000)?).await?
        }
        _ => return Err(BAD),
    };
    if !changed {
        return Err(DENIED);
    }
    Ok(())
}
