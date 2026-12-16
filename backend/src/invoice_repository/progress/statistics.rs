mod dao;
use super::*;
use crate::invoice_repository::period::utc;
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
    let observed = jiff::Timestamp::now().as_microsecond();
    let (elapsed, completed) = duration_summary(db, observed).await?;
    let lecturers = if premium {
        lecturer_summary(db, &run, completed).await?
    } else {
        json!([])
    };
    let rows = dao::members(db).await?;
    let marks = attendance_summary(
        db,
        &utc(jiff::Timestamp::from_microsecond(observed).map_err(|_| INVALID)?),
    )
    .await?;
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

#[derive(Default)]
struct DurationSummary {
    elapsed: i64,
    latest: Option<i64>,
}
impl DurationSummary {
    fn observe(&mut self, end: i64, observed: i64) {
        self.elapsed += i64::from(end <= observed);
        self.latest = std::cmp::max(self.latest, Some(end));
    }
    fn completed(&self, observed: i64) -> bool {
        self.latest.is_some_and(|end| end < observed)
    }
}
async fn duration_summary(db: &mut PgConnection, observed: i64) -> Result<(i64, bool)> {
    let mut ends = dao::ends(db);
    let mut summary = DurationSummary::default();
    while let Some(row) = std::future::poll_fn(|cx| ends.as_mut().poll_next(cx)).await {
        let end = match row?.as_str() {
            "infinity" => i64::MAX,
            "-infinity" => i64::MIN,
            at => crate::invoice_repository::period::stamp(at)?.as_microsecond(),
        };
        summary.observe(end, observed);
    }
    Ok((summary.elapsed, summary.completed(observed)))
}

#[test]
fn attendance_counts_at_end_while_ratings_require_strict_completion() {
    let mut s = DurationSummary::default();
    assert!(!s.completed(100));
    s.observe(100, 100);
    s.observe(99, 100);
    assert_eq!(s.elapsed, 2);
    assert!(!s.completed(100));
    assert!(s.completed(101));
    s.observe(102, 100);
    assert!(!s.completed(101));
    assert_eq!(s.elapsed, 2);
}
async fn lecturer_summary(db: &mut PgConnection, run: &str, completed: bool) -> Result<Value> {
    let mut scores = dao::scores(db, run, completed);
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
    let mut rows = dao::marks(db, observed);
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
