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
    for (attempt, row) in sorted {
        let version = number(&row["review_version"], 0, 999999999)?;
        let rubric = number(&row["rubric_version"], 1, 999999999)?;
        review(db, s, row, version, Some(rubric)).await?;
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
    let key = value_id(v, "attempt_id")?;
    let denied = || if imported.is_some() { STALE } else { DENIED };
    let head = super::super::ordered_rows::number(
        db,
        sqlx::query(
            "select version::int from private.coursework_reviews where attempt_id=$1::text::uuid",
        )
        .bind(&key),
    )
    .await?;
    let r=sqlx::query("select a.user_id::text,a.team_id::text,a.mine,a.assignment_version,a.current_member,a.team_rubric::text,a.rubric::text,
        r.version,r.scores::text,r.state,r.feedback,r.private_note,exists(select from private.coursework_attempts later where later.attempt_no>a.attempt_no
        and (later.team_id=a.team_id or (a.team_id is null and later.team_id is null and later.user_id=a.user_id))) later
        from private.coursework_attempts a left join private.coursework_reviews r on r.attempt_id=a.id and r.version=$2
        where a.id=$1::text::uuid").bind(&key).bind(head).fetch_optional(&mut *db).await?.ok_or_else(denied)?;
    let user = text(&r, "user_id")?;
    if user == s.actor || (flag(&r, "mine")? && (imported.is_some() || s.learner)) {
        return Err(denied());
    }
    let team = optional(&r, "team_id")?;
    let subjects: Vec<String> = if let Some(team) = team {
        sqlx::query_scalar("select user_id::text from private.coursework_members where team_id=$1::text::uuid and status is not null order by user_id")
            .bind(team).fetch_all(&mut *db).await?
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
    sqlx::query("insert into private.cw_assign_reviews(attempt_id,version,state,scores,feedback,private_note) values($1::text::uuid,$2,$3,$4::text::jsonb,$5,$6)")
        .bind(&key).bind(version.checked_add(1).ok_or(STALE)?).bind(state).bind(v["scores"].to_string()).bind(feedback).bind(note).execute(&mut *db).await?;
    if state != "draft" {
        let action_time = jiff::Timestamp::now().to_string();
        // Refresh all existing recipient notices in one bounded statement,
        // then let Rust choose which recipients still need initial creation.
        let changed: Vec<String> = sqlx::query_scalar(
            "with recipients as materialized (
                select id from private.cw_assign_notifications
                where user_id=any($2::text[]::uuid[]) and resource_id=$3::text::uuid
                order by user_id,id for update
             )
             update private.cw_assign_notifications n set created_at=$1::text::timestamptz,read_at=null
             from recipients r where n.id=r.id returning n.user_id::text",
        )
        .bind(&action_time)
        .bind(&subjects)
        .bind(&key)
        .fetch_all(&mut *db)
        .await?;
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
