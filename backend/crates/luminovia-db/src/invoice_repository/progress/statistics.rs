mod dao;
use super::*;
use crate::invoice_repository::period::utc;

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
    let mut rows = dao::attendance(
        db,
        &utc(jiff::Timestamp::from_microsecond(observed).map_err(|_| INVALID)?),
    );
    let mut page = AttendancePage::default();
    let mut current = None::<Participant>;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (key, name, register, state) = row?;
        if current.as_ref().is_some_and(|p| p.key != key) {
            page.push(
                current.take().ok_or(INVALID)?,
                after.as_deref(),
                filter,
                elapsed,
            );
        }
        let participant = current.get_or_insert_with(|| Participant {
            key,
            name,
            ..Default::default()
        });
        participant.mark(register.as_deref(), state.as_deref());
    }
    if let Some(last) = current {
        page.push(last, after.as_deref(), filter, elapsed);
    }
    let AttendancePage {
        count,
        present,
        absent,
        excused,
        mut participants,
    } = page;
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

#[derive(Default)]
struct Participant {
    key: String,
    name: String,
    present: i64,
    absent: i64,
    excused: i64,
}
impl Participant {
    fn mark(&mut self, register: Option<&str>, state: Option<&str>) {
        match (register, state) {
            (Some("present"), _) | (None, Some("attended")) => self.present += 1,
            (Some("absent"), _) | (None, Some("absent")) => self.absent += 1,
            (Some("excused"), _) => self.excused += 1,
            _ => (),
        }
    }
}

#[derive(Default)]
struct AttendancePage {
    count: usize,
    present: i64,
    absent: i64,
    excused: i64,
    participants: Vec<Value>,
}
impl AttendancePage {
    // Totals cover the course even when the response only contains one filtered page.
    fn push(&mut self, p: Participant, after: Option<&str>, filter: &str, elapsed: i64) {
        self.count += 1;
        self.present += p.present;
        self.absent += p.absent;
        self.excused += p.excused;
        if self.participants.len() > 50 || after.is_some_and(|k| k >= p.key.as_str()) {
            return;
        }
        let include = match filter {
            "absent" => p.absent > 0,
            "excused" => p.excused > 0,
            "unmarked" => p.present + p.absent + p.excused < elapsed,
            _ => true,
        };
        if include {
            self.participants.push(json!({"user_id":p.key,"name":p.name,"present":p.present,"absent":p.absent,"excused":p.excused}));
        }
    }
}

#[test]
fn filtered_page_counts_every_member_and_keeps_only_one_lookahead() {
    let mut page = AttendancePage::default();
    for index in 0..80 {
        let mut p = Participant {
            key: format!("{index:02}"),
            ..Default::default()
        };
        p.mark(None, Some("attended"));
        p.mark(Some("excused"), Some("absent"));
        page.push(p, Some("09"), "excused", 2);
    }
    assert_eq!(
        (page.count, page.present, page.absent, page.excused),
        (80, 80, 0, 80)
    );
    assert_eq!(page.participants.len(), 51);
    assert_eq!(page.participants[0]["user_id"], "10");
    assert_eq!(page.participants[50]["user_id"], "60");
}
#[test]
fn unmarked_includes_missing_records_and_excludes_completed_registers() {
    let mut page = AttendancePage::default();
    let mut missing = Participant::default();
    missing.mark(None, None);
    page.push(missing, None, "unmarked", 1);
    let mut recorded = Participant::default();
    recorded.mark(Some("absent"), Some("attended"));
    page.push(recorded, None, "unmarked", 1);
    assert_eq!(
        (
            page.count,
            page.present,
            page.absent,
            page.participants.len()
        ),
        (2, 0, 1, 1)
    );
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires a disposable PostgreSQL fixture"]
async fn attendance_preserves_unmarked_members_and_pending_ratings_need_no_scores() {
    use crate::invoice_repository::dao_fixture::{self as fixture, Kind::*};
    let mut db = fixture::begin().await;
    let a = "00000000-0000-0000-0000-000000000001";
    let b = "00000000-0000-0000-0000-000000000002";
    let at = "2027-01-01T10:00:00Z";
    fixture::table(
        &mut db,
        "progress_members",
        &[("user_id", Uuid), ("name", Text)],
    )
    .await;
    fixture::table(
        &mut db,
        "progress_marks",
        &[
            ("user_id", Uuid),
            ("state", Text),
            ("register_status", Text),
            ("ends_at", Instant),
        ],
    )
    .await;
    for (id, name, end) in [(b, "B", "2027-01-01T10:00:00.000001Z"), (a, "A", at)] {
        fixture::row(
            &mut db,
            "progress_members",
            &[("user_id", id), ("name", name)],
        )
        .await;
        fixture::row(
            &mut db,
            "progress_marks",
            &[
                ("user_id", id),
                ("state", "attended"),
                ("register_status", "excused"),
                ("ends_at", end),
            ],
        )
        .await;
    }
    {
        let mut rows = dao::attendance(&mut db, at);
        let mut participants = Vec::new();
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            participants.push(row.unwrap());
        }
        assert_eq!(
            participants,
            vec![
                (
                    a.into(),
                    "A".into(),
                    Some("excused".into()),
                    Some("attended".into())
                ),
                (b.into(), "B".into(), None, None)
            ]
        );
    }
    fixture::table(
        &mut db,
        "evaluation_lecturers",
        &[("run_id", Uuid), ("id", Uuid), ("display_name", Text)],
    )
    .await;
    fixture::row(
        &mut db,
        "evaluation_lecturers",
        &[("run_id", a), ("id", b), ("display_name", "B")],
    )
    .await;
    let pending = lecturer_summary(&mut db, a, false).await.unwrap();
    assert_eq!(
        pending,
        json!([{"id":b,"name":"B","count":0,"average":null}])
    );
    fixture::table(
        &mut db,
        "progress_scores",
        &[("subject_id", Uuid), ("score", Integer)],
    )
    .await;
    for score in ["3", "4"] {
        fixture::row(
            &mut db,
            "progress_scores",
            &[("subject_id", b), ("score", score)],
        )
        .await;
    }
    let complete = lecturer_summary(&mut db, a, true).await.unwrap();
    assert_eq!(
        complete,
        json!([{"id":b,"name":"B","count":2,"average":3.5}])
    );
}
