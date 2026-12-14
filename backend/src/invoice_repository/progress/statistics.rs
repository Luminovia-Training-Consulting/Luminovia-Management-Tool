use super::*;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_run_id: String,
    p_after_user_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    p_run_id: String,
    p_after_user_id: Option<String>,
    p_attendance_filter: String,
}
pub(super) async fn read(db: &mut PgConnection, input: Page) -> Result<Value> {
    filtered(
        db,
        Filter {
            p_run_id: input.p_run_id,
            p_after_user_id: input.p_after_user_id,
            p_attendance_filter: "all".into(),
        },
    )
    .await
}
pub(super) async fn filtered(db: &mut PgConnection, input: Filter) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    let after = input.p_after_user_id.as_deref().map(id).transpose()?;
    let premium = context(db, &run, None)
        .await?
        .try_get::<bool, _>("premium")?;
    let filter = input.p_attendance_filter.as_str();
    if !matches!(filter, "all" | "absent" | "unmarked" | "excused") {
        return Err(BAD);
    }
    // Pin the instant across reads. A session ending exactly at that instant
    // counts towards attendance but ratings remain hidden until strictly later.
    let observed: String = sqlx::query_scalar("select statement_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    let (elapsed, completed) = duration_summary(db, &observed).await?;
    let lecturers = if premium {
        lecturer_summary(db, &run, completed).await?
    } else {
        json!([])
    };
    let rows: Vec<(String, String)> =
        sqlx::query_as("select user_id::text,name from private.progress_members order by user_id")
            .fetch_all(&mut *db)
            .await?;
    let marks = attendance_summary(db, &observed).await?;
    let count = rows.len();
    let (mut present, mut absent, mut excused) = (0_i64, 0_i64, 0_i64);
    let mut participants = vec![];
    for (key, name) in rows {
        let (p, a, e) = marks.get(&key).copied().unwrap_or_default();
        present += p;
        absent += a;
        excused += e;
        if participants.len() > 50 || after.as_deref().is_some_and(|k| k >= key.as_str()) {
            continue;
        }
        let include = match filter {
            "absent" => a > 0,
            "excused" => e > 0,
            "unmarked" => p + a + e < elapsed,
            _ => true,
        };
        if include {
            participants
                .push(json!({"user_id":key,"name":name,"present":p,"absent":a,"excused":e}));
        }
    }
    let more = participants.len() > 50;
    participants.truncate(50);
    let next = participants.last().filter(|_| more).map(|p| &p["user_id"]);
    Ok(
        json!({"totals":{"elapsed_sessions":elapsed,"participants":count,"present":present,"absent":absent,"excused":excused},
 "premium":premium,"completed":completed,"lecturers":lecturers,"participants":participants,"next_after":next}),
    )
}

async fn duration_summary(db: &mut PgConnection, observed: &str) -> Result<(i64, bool)> {
    let sessions: Vec<(bool, bool)> = sqlx::query_as(
        "select ends_at<=$1::text::timestamptz,ends_at<$1::text::timestamptz from private.progress_sessions",
    )
    .bind(observed).fetch_all(db).await?;
    Ok((
        sessions.iter().filter(|(elapsed, _)| *elapsed).count() as i64,
        !sessions.is_empty() && sessions.iter().all(|(_, complete)| *complete),
    ))
}

async fn lecturer_summary(db: &mut PgConnection, run: &str, completed: bool) -> Result<Value> {
    let mut scores = sqlx::query_as::<_, (String, String, Option<i64>)>(
        "select t.id::text,t.display_name,e.score::bigint
         from (select distinct run_id,id,display_name from private.evaluation_lecturers) t
         left join private.progress_scores e on $2 and e.subject_id=t.id
         where t.run_id=$1::text::uuid order by t.display_name,t.id",
    )
    .bind(run)
    .bind(completed)
    .fetch(db);
    let mut rows = Vec::new();
    let mut current = None::<(String, String, u64, i64)>;
    while let Some(score) = std::future::poll_fn(|cx| scores.as_mut().poll_next(cx)).await {
        let (id, name, score) = score?;
        if current.as_ref().is_some_and(|(key, _, _, _)| *key != id) {
            rows.push(lecturer_rating(current.take().ok_or(INVALID)?));
        }
        let (_, _, count, total) = current.get_or_insert((id, name, 0, 0));
        if let Some(score) = score {
            *count += 1;
            *total += score;
        }
    }
    if let Some(lecturer) = current {
        rows.push(lecturer_rating(lecturer));
    }
    Ok(Value::Array(rows))
}

fn lecturer_rating((id, name, count, sum): (String, String, u64, i64)) -> Value {
    json!({"id":id,"name":name,"count":count,
           "average":(count != 0).then(|| sum as f64 / count as f64)})
}

async fn attendance_summary(
    db: &mut PgConnection,
    observed: &str,
) -> Result<BTreeMap<String, (i64, i64, i64)>> {
    let mut rows = sqlx::query_as::<_, (String, Option<String>, String)>(
        "select user_id::text,register_status,state from private.progress_marks where ends_at<=$1::text::timestamptz",
    ).bind(observed).fetch(db);
    let mut totals = BTreeMap::<String, (i64, i64, i64)>::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (user, register, state) = row?;
        let (present, absent, excused) = totals.entry(user).or_default();
        match (register.as_deref(), state.as_str()) {
            (Some("present"), _) | (None, "attended") => *present += 1,
            (Some("absent"), _) | (None, "absent") => *absent += 1,
            (Some("excused"), _) => *excused += 1,
            _ => (),
        }
    }
    Ok(totals)
}
