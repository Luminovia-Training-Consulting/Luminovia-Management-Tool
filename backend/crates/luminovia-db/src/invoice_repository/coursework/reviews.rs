use super::*;
pub(super) async fn import(
    db: &mut PgConnection,
    s: &Scope,
    key: &str,
    v: &Value,
) -> Result<Value> {
    let rows = v["rows"].as_array().ok_or(BAD)?;
    if !(1..=25).contains(&rows.len()) {
        return Err(BAD);
    }
    let mut sorted = BTreeMap::new();
    for row in rows {
        fields(
            row,
            &["attempt_id", "review_version", "rubric_version", "scores"],
        )?;
        if sorted.insert(value_id(row, "attempt_id")?, row).is_some() {
            return Err(BAD);
        }
    }
    let attempt_ids: Vec<String> = sorted.keys().cloned().collect();
    let mut prefetched = review_dao::reviews_batch(db, &attempt_ids).await?;
    for (attempt, row) in sorted {
        let version = number(&row["review_version"], 0, 999999999)?;
        let rubric = number(&row["rubric_version"], 1, 999999999)?;
        review_with_row(
            db,
            s,
            row,
            version,
            Some(rubric),
            Some(prefetched.remove(&attempt)),
        )
        .await?;
        actions::record(db, s, "review", key, &attempt).await?;
    }
    Ok(json!({"id":key,"imported":rows.len()}))
}
fn comment<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    if v.get(k).is_none_or(Value::is_null) {
        return Ok("");
    }
    string(v, k, 0, 4000)
}
pub(super) async fn review(
    db: &mut PgConnection,
    s: &Scope,
    v: &Value,
    expected: i32,
    imported: Option<i32>,
) -> Result<String> {
    review_with_row(db, s, v, expected, imported, None).await
}
async fn review_with_row(
    db: &mut PgConnection,
    s: &Scope,
    v: &Value,
    expected: i32,
    imported: Option<i32>,
    prefetched: Option<Option<PgRow>>,
) -> Result<String> {
    let key = value_id(v, "attempt_id")?;
    let denied = || if imported.is_some() { STALE } else { DENIED };
    let r = match prefetched {
        Some(row) => row.ok_or_else(denied)?,
        None => review_dao::review(db, &key).await?.ok_or_else(denied)?,
    };
    let user = text(&r, "user_id")?;
    if user == s.actor || (flag(&r, "mine")? && (imported.is_some() || s.learner)) {
        return Err(denied());
    }
    let team = optional(&r, "team_id")?;
    let subjects: Vec<String> = if let Some(team) = team {
        review_dao::subjects(db, team).await?
    } else {
        vec![user.to_owned()]
    };
    let version = r.try_get::<Option<i32>, _>("version")?.unwrap_or(0);
    if version != expected {
        return Err(STALE);
    }
    let (state, feedback, note) = if let Some(pinned) = imported {
        if pinned != n(&r, "assignment_version")?
            || !matches!(optional(&r, "state")?, None | Some("draft"))
            || (team.is_none() && !flag(&r, "current_member")?)
        {
            return Err(STALE);
        }
        subject(db, subjects.first().ok_or(STALE)?)
            .await
            .map_err(|e| {
                if matches!(e, ReadError::Denied) {
                    STALE
                } else {
                    e
                }
            })?;
        if version > 0 && data(&r, "scores")? == v["scores"] {
            return Err(BAD);
        }
        (
            "draft",
            optional(&r, "feedback")?.unwrap_or(""),
            optional(&r, "private_note")?.unwrap_or(""),
        )
    } else {
        let state = v["state"].as_str().ok_or(BAD)?;
        let feedback = comment(v, "feedback")?;
        if !matches!(state, "draft" | "released" | "revision_requested")
            || (state == "revision_requested" && (feedback.is_empty() || flag(&r, "later")?))
        {
            return Err(BAD);
        }
        (state, feedback, comment(v, "private_note")?)
    };
    let rubric = data(
        &r,
        if optional(&r, "team_rubric")?.is_some() {
            "team_rubric"
        } else {
            "rubric"
        },
    )?;
    scores(&rubric, &v["scores"])?;
    crate::invoice_repository::insert_dao::cw_assign_reviews(
        &mut *db,
        &key,
        version.checked_add(1).ok_or(STALE)?,
        state,
        v["scores"].to_string(),
        feedback,
        note,
    )
    .await?;
    if state != "draft" {
        let action_time = jiff::Timestamp::now().to_string();
        // Refresh all existing recipient notices in one bounded statement,
        // then let Rust choose which recipients still need initial creation.
        let changed = review_dao::refresh(db, &key, &subjects, action_time).await?;
        let existing: std::collections::BTreeSet<_> = changed.into_iter().collect();
        for recipient in subjects
            .iter()
            .filter(|recipient| !existing.contains(*recipient))
        {
            crate::invoice_repository::notification_create::Notice::Feedback { user: recipient }
                .insert(db, &key)
                .await?;
        }
    }
    Ok(key)
}
