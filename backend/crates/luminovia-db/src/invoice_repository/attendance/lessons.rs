use super::*;
mod wire_read_dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseLessonLogListInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct List {
    p_scope: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
    p_course_run_id: Option<String>,
}
fn default_limit() -> i64 {
    25
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseLessonLogDetailInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Detail {
    p_session_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SignCourseLessonLogInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Sign {
    p_session_id: String,
    p_expected_revision: i32,
    p_expected_start: String,
    p_expected_end: String,
    p_topic: String,
    p_description: String,
    p_request_id: String,
}

async fn scope(db: &mut PgConnection, value: &str) -> Result<()> {
    if !matches!(value, "own" | "management" | "customer" | "detail") {
        return Err(BAD);
    }
    local_context!(&mut *db, "att_lesson_scope" => value).await?;
    crate::invoice_repository::row_dao::att_lesson_actor()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
struct LessonPage {
    items: Vec<Value>,
    has_more: bool,
}

async fn load(
    db: &mut PgConnection,
    cursor: &Cursor,
    run: Option<String>,
    key: Option<String>,
) -> Result<LessonPage> {
    let detail = key.is_some();
    // PostgreSQL persists microseconds. Use one cutoff for pagination and
    // the detail decision, even if a session ends while fetching history.
    let now =
        Timestamp::from_microsecond(Timestamp::now().as_microsecond()).map_err(|_| INVALID)?;
    let mut slots = dao::slots(db, cursor, run, key, utc(now)).await?;
    let has_more = slots.len() > cursor.limit as usize;
    // The extra row establishes pagination only. Never fetch its signed content.
    slots.truncate(cursor.limit as usize);
    let mut keys = Vec::with_capacity(slots.len());
    let mut eligible = Vec::new();
    let mut sessions = Vec::with_capacity(slots.len());
    for slot in slots {
        let id = text(&slot, "id")?.to_owned();
        let end = stamp(text(&slot, "ends_at")?)?;
        let sign = end <= now && slot.try_get::<bool, _>("signable")?;
        if sign {
            eligible.push(id.clone());
        }
        keys.push(id);
        sessions.push((slot, end, sign));
    }
    if keys.is_empty() {
        return Ok(LessonPage {
            items: Vec::new(),
            has_more,
        });
    }
    let heads = wire_read_dao::latest_revisions(db, eligible).await?;
    let versions = dao::versions(db, keys, if detail { 25 } else { 1 }).await?;
    let mut grouped = std::collections::BTreeMap::<String, Vec<Value>>::new();
    for r in versions {
        grouped
            .entry(text(&r, "id")?.into())
            .or_default()
            .push(receipt(&r)?);
    }
    let mut items = Vec::with_capacity(sessions.len());
    for (s, end, sign) in sessions {
        let key = text(&s, "id")?;
        let mut versions = grouped.remove(key).unwrap_or_default().into_iter();
        let signed = versions.next();
        if !sign && signed.is_none() {
            if detail && end > now {
                return Err(DENIED);
            }
            return Err(INVALID);
        }
        items.push(json!({"session_id":key,"course_run_id":text(&s,"course_run_id")?,"title":text(&s,"title")?,
 "lecturer_name":text(&s,"lecturer_name")?,"scheduled_start":utc(stamp(text(&s,"starts_at")?)?),
 "scheduled_end":utc(end),"time_zone":text(&s,"time_zone")?,
 "can_sign":sign,"expected_revision":sign.then_some(heads.get(key).copied().unwrap_or_default()),
 "signed":signed,"history":versions.collect::<Vec<_>>()}));
    }
    Ok(LessonPage { items, has_more })
}
pub(super) async fn list(db: &mut PgConnection, input: List) -> Result<Value> {
    let cursor = Cursor::new(input.p_before_at, input.p_before_id, input.p_limit, 50)?;
    let run = input.p_course_run_id.as_deref().map(id).transpose()?;
    if input.p_scope == "detail" {
        return Err(BAD);
    }
    scope(db, &input.p_scope).await?;
    let LessonPage {
        items,
        has_more: more,
    } = load(db, &cursor, run, None).await?;
    Ok(json!({"items":items,"has_more":more}))
}
pub(super) async fn detail(db: &mut PgConnection, input: Detail) -> Result<Value> {
    let key = id(&input.p_session_id)?;
    scope(db, "detail").await?;
    let cursor = Cursor::new(None, None, 1, 1)?;
    load(db, &cursor, None, Some(key))
        .await?
        .items
        .pop()
        .ok_or(DENIED)
}
pub(super) async fn sign(db: &mut PgConnection, input: Sign) -> Result<Value> {
    lms(db).await?;
    let key = id(&input.p_session_id)?;
    let req = id(&input.p_request_id)?;
    let topic = bounded(&input.p_topic, 1, 200)?;
    let description = bounded(&input.p_description, 1, 4000)?;
    let start = time(&input.p_expected_start)?;
    let end = time(&input.p_expected_end)?;
    let expected = input.p_expected_revision;
    if expected < 0 {
        return Err(BAD);
    }
    context(db, "", &key).await?;
    let (actor, name) = profile(db).await?;
    advisory(db, &actor).await?;
    advisory(db, &format!("course-lesson-log:{actor}:{req}")).await?;
    crate::invoice_repository::row_dao::att_sign_claim()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::att_sign_session()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let current = crate::invoice_repository::projection_dao::att_sign_scope()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let run = text(&current, "course_run_id")?;
    let org = current.try_get::<Option<&str>, _>("organisation_id")?;
    let rev = expected.checked_add(1).ok_or(STALE)?;
    let existing = wire_read_dao::signing_request(db, &req).await?;
    if let Some(row) = existing {
        if text(&row, "session_id")? != key
            || text(&row, "course_run_id")? != run
            || row.try_get::<Option<&str>, _>("organisation_id")? != org
            || row.try_get::<i32, _>("revision")? != rev
            || stamp(text(&row, "scheduled_start")?)? != start
            || stamp(text(&row, "scheduled_end")?)? != end
            || text(&row, "topic")? != topic
            || text(&row, "description")? != description
        {
            return Err(BAD);
        }
        return receipt(&row);
    }
    if current.try_get::<bool, _>("blocked")? {
        return Err(DENIED);
    }
    if wire_read_dao::current_revision(db, &key).await? != expected
        || stamp(text(&current, "starts_at")?)? != start
        || stamp(text(&current, "ends_at")?)? != end
    {
        return Err(STALE);
    }
    if end > jiff::Timestamp::now() {
        return Err(BAD);
    }
    let signed = dao::sign(
        db,
        dao::Signature {
            session: &key,
            revision: rev,
            run,
            org,
            lecturer: name,
            start: utc(start),
            end: utc(end),
            zone: text(&current, "time_zone")?,
            topic,
            description,
            request: &req,
        },
    )
    .await?;
    audit(
        db,
        "course_lesson_log.signed",
        &key,
        json!({"course_run_id":run,"revision":rev}),
    )
    .await?;
    receipt(&signed)
}
fn receipt(row: &PgRow) -> Result<Value> {
    use super::super::records::instant;
    Ok(
        json!({"revision":row.try_get::<i32,_>("revision")?,"lecturer_name":text(row,"lecturer_name")?,
    "scheduled_start":instant(text(row,"scheduled_start")?)?,"scheduled_end":instant(text(row,"scheduled_end")?)?,
    "time_zone":text(row,"time_zone")?,"topic":text(row,"topic")?,"description":text(row,"description")?,
    "signed_at":instant(text(row,"signed_at")?)?}),
    )
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires a disposable PostgreSQL fixture"]
async fn lesson_page_skips_lookahead_and_preserves_private_revision_heads() {
    use crate::invoice_repository::dao_fixture::{self as fixture, Kind::*};
    let mut db = fixture::begin().await;
    let first = "00000000-0000-0000-0000-000000000003";
    let next = "00000000-0000-0000-0000-000000000002";
    let run = "00000000-0000-0000-0000-000000000001";
    let start = "2024-01-01T10:00:00Z";
    let end = "2024-01-01T12:00:00Z";
    fixture::table(
        &mut db,
        "att_lesson_scope_rows",
        &[
            ("id", Uuid),
            ("course_run_id", Uuid),
            ("starts_at", Instant),
            ("ends_at", Instant),
            ("title", Text),
            ("lecturer_name", Text),
            ("time_zone", Text),
            ("signable", Boolean),
        ],
    )
    .await;
    fixture::table(
        &mut db,
        "att_lesson_versions",
        &[
            ("session_id", Uuid),
            ("revision", Integer),
            ("lecturer_name", Text),
            ("scheduled_start", Instant),
            ("scheduled_end", Instant),
            ("time_zone", Text),
            ("topic", Text),
            ("description", Text),
            ("signed_at", Instant),
        ],
    )
    .await;
    for (id, signable) in [(first, "false"), (next, "true")] {
        fixture::row(
            &mut db,
            "att_lesson_scope_rows",
            &[
                ("id", id),
                ("course_run_id", run),
                ("starts_at", start),
                ("ends_at", end),
                ("title", "Course"),
                ("lecturer_name", "Teacher"),
                ("time_zone", "UTC"),
                ("signable", signable),
            ],
        )
        .await;
    }
    fixture::row(
        &mut db,
        "att_lesson_versions",
        &[
            ("session_id", first),
            ("revision", "1"),
            ("lecturer_name", "Teacher"),
            ("scheduled_start", start),
            ("scheduled_end", end),
            ("time_zone", "UTC"),
            ("topic", "Topic"),
            ("description", "Notes"),
            ("signed_at", end),
        ],
    )
    .await;
    // The signable lookahead must not require the revision relation yet.
    let cursor = Cursor::new(None, None, 1, 50).unwrap();
    let page = load(&mut db, &cursor, None, None).await.unwrap();
    assert!(page.has_more);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0]["session_id"], first);
    assert_eq!(page.items[0]["signed"]["revision"], 1);
    assert!(page.items[0]["expected_revision"].is_null());

    fixture::table(
        &mut db,
        "att_revision_numbers",
        &[("session_id", Uuid), ("revision", Integer)],
    )
    .await;
    for (id, rev) in [(first, "10"), (next, "3"), (next, "1"), (next, "2")] {
        fixture::row(
            &mut db,
            "att_revision_numbers",
            &[("session_id", id), ("revision", rev)],
        )
        .await;
    }
    let cursor = Cursor::new(Some(start.into()), Some(first.into()), 1, 50).unwrap();
    let page = load(&mut db, &cursor, None, None).await.unwrap();
    assert!(!page.has_more);
    assert_eq!(page.items[0]["session_id"], next);
    assert_eq!(page.items[0]["expected_revision"], 3);
    assert!(page.items[0]["signed"].is_null());
    assert_eq!(
        wire_read_dao::current_revision(&mut db, next)
            .await
            .unwrap(),
        3
    );
    assert_eq!(
        wire_read_dao::current_revision(&mut db, run).await.unwrap(),
        0
    );
}
