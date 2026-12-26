use super::*;
use crate::invoice_repository::learning_notices::Notice;
use crate::invoice_repository::learning_remaining::attendance_register_status;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SaveCourseSessionAttendanceInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_run_id: String,
    p_session_id: String,
    p_user_id: String,
    p_status: String,
    p_arrival_at: Option<String>,
    p_departure_at: Option<String>,
    p_note: Option<String>,
    p_reason: Option<String>,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Import {
    p_run_id: String,
    p_session_id: String,
    p_rows: Vec<Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mark {
    user_id: String,
    status: String,
    arrival_at: Value,
    departure_at: Value,
    note: String,
    reason: String,
    expected_version: i32,
}
// Both writers record the same audit contract. The initial state is an
// object with ten nulls, never SQL NULL or an empty object.
#[derive(Default, serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub(crate) struct AttendanceSnapshot {
    session_id: Option<String>,
    user_id: Option<String>,
    pub(in crate::invoice_repository) state: Option<String>,
    pub(in crate::invoice_repository) minutes: Option<i32>,
    pub(in crate::invoice_repository) version: Option<i32>,
    updated_at: Option<String>,
    pub(in crate::invoice_repository) register_status: Option<String>,
    arrival_at: Option<String>,
    departure_at: Option<String>,
    staff_note: Option<String>,
}
impl AttendanceSnapshot {
    pub(in crate::invoice_repository) fn read(row: Option<PgRow>) -> Result<Self> {
        let Some(row) = row else {
            return Ok(Self::default());
        };
        let instant = crate::invoice_repository::records::instant;
        Ok(Self {
            session_id: Some(row.try_get("session_id")?),
            user_id: Some(row.try_get("user_id")?),
            state: Some(row.try_get("state")?),
            minutes: Some(row.try_get("minutes")?),
            version: Some(row.try_get("version")?),
            updated_at: Some(instant(text(&row, "updated_at")?)?),
            register_status: row.try_get("register_status")?,
            arrival_at: row
                .try_get::<Option<&str>, _>("arrival_at")?
                .map(instant)
                .transpose()?,
            departure_at: row
                .try_get::<Option<&str>, _>("departure_at")?
                .map(instant)
                .transpose()?,
            staff_note: Some(row.try_get("staff_note")?),
        })
    }
    pub(in crate::invoice_repository) fn audit(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|_| INVALID)
    }
    pub(in crate::invoice_repository) fn changed(&self, state: &str, minutes: i32) -> bool {
        self.state.as_deref() != Some(state) || self.minutes != Some(minutes)
    }
}
struct Session {
    run: String,
    key: String,
    manager: bool,
    start: Timestamp,
    end: Timestamp,
}
impl Session {
    async fn lock(db: &mut PgConnection, run: &str, key: String) -> Result<Self> {
        context(db, run, &key).await?;
        let (edition, manager): (String, bool) =
            crate::invoice_repository::projection_dao::att_session_by_edition()
                .record_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        let internal = edition == "internal";
        if !internal {
            crate::invoice_repository::row_dao::att_write_install()
                .optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            profile(db).await?;
            crate::invoice_repository::row_dao::att_lock_roles()
                .drain(&mut *db)
                .await?;
        }
        crate::invoice_repository::row_dao::att_write_run()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if internal {
            lms(db).await?
        }
        crate::invoice_repository::row_dao::att_write_org()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if !internal {
            crate::invoice_repository::row_dao::att_write_client()
                .drain(&mut *db)
                .await?;
            crate::invoice_repository::row_dao::att_write_session()
                .optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
        let (start, end): (String, String) =
            crate::invoice_repository::projection_dao::att_session_by_starts_at()
                .record_optional(db)
                .await?
                .ok_or(DENIED)?;
        let start = stamp(&start)?;
        if start > jiff::Timestamp::now() {
            return Err(DENIED);
        }
        Ok(Self {
            run: run.to_owned(),
            key,
            manager,
            start,
            end: stamp(&end)?,
        })
    }

    async fn subject(&self, db: &mut PgConnection, user: &str) -> Result<()> {
        local_context!(&mut *db, "att_user" => user).await?;
        if !self.manager {
            crate::invoice_repository::row_dao::att_write_profile()
                .optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            crate::invoice_repository::row_dao::att_write_role()
                .optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            crate::invoice_repository::row_dao::att_write_membership()
                .optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
        crate::invoice_repository::row_dao::att_write_enrolment()
            .optional(db)
            .await?
            .ok_or(DENIED)?;
        Ok(())
    }
}

pub(super) fn minutes(start: Timestamp, end: Timestamp) -> i64 {
    let micros = (end.as_microsecond() - start.as_microsecond()).max(0);
    (micros + 59_999_999) / 60_000_000
}

fn timestamp(value: &Value, strict: bool) -> Result<Option<Timestamp>> {
    if value.is_null() {
        return Ok(None);
    }
    let raw = value.as_str().ok_or(BAD)?;
    if strict {
        let bytes = raw.as_bytes();
        if !raw.is_ascii()
            || bytes.len() < 17
            || bytes[10] != b'T'
            || bytes[4] != b'-'
            || bytes[7] != b'-'
            || bytes[13] != b':'
        {
            return Err(BAD);
        }
        let local = if let Some(local) = raw.strip_suffix('Z') {
            local
        } else {
            let pos = bytes.len() - 6;
            if !matches!(bytes[pos], b'+' | b'-') || bytes[pos + 3] != b':' {
                return Err(BAD);
            }
            &raw[..pos]
        };
        if local.len() != 16
            && !(local.len() >= 19
                && bytes[16] == b':'
                && (local.len() == 19
                    || (local.len() > 20
                        && bytes[19] == b'.'
                        && bytes[20..local.len()].iter().all(u8::is_ascii_digit))))
        {
            return Err(BAD);
        }
    }
    Ok(Some(time(raw)?))
}

impl Mark {
    async fn write(&self, db: &mut PgConnection, session: &Session, strict: bool) -> Result<Value> {
        session.subject(db, &self.user_id).await?;
        let present = match self.status.as_str() {
            "present" => true,
            "absent" | "excused" => false,
            _ => return Err(BAD),
        };
        let note = bounded(&self.note, 0, 1000)?;
        let reason = bounded(
            &self.reason,
            if self.expected_version > 0 { 3 } else { 0 },
            500,
        )?;
        let arrival = timestamp(&self.arrival_at, strict)?;
        let departure = timestamp(&self.departure_at, strict)?;
        if self.expected_version < 0
            || (!present && (arrival.is_some() || departure.is_some()))
            || arrival.is_some_and(|at| {
                at > session.end
                    || session.start.as_microsecond() - at.as_microsecond() > 3_600_000_000
            })
            || departure.is_some_and(|at| {
                at < session.start
                    || at.as_microsecond() - session.end.as_microsecond() > 3_600_000_000
            })
            || arrival.zip(departure).is_some_and(|(a, d)| d < a)
        {
            return Err(BAD);
        }
        advisory(db, &format!("attendance:{}:{}", session.key, self.user_id)).await?;
        let old = AttendanceSnapshot::read(
            crate::invoice_repository::projection_dao::att_write_mark()
                .row_optional(&mut *db)
                .await?,
        )?;
        let previous = old.version.unwrap_or_default();
        if previous != self.expected_version {
            return Err(STALE);
        }
        if crate::invoice_repository::row_dao::att_completions()
            .optional(&mut *db)
            .await?
            .is_some()
        {
            return Err(BAD);
        }
        let duration = if present {
            minutes(
                session.start.max(arrival.unwrap_or(session.start)),
                session.end.min(departure.unwrap_or(session.end)),
            )
        } else {
            0
        };
        let duration = i32::try_from(duration).map_err(|_| BAD)?;
        let state = if present { "attended" } else { "absent" };
        let arrival = arrival.map(utc);
        let departure = departure.map(utc);
        let new = json!({"state":state,"minutes":duration,"register_status":self.status,"arrival_at":arrival,"departure_at":departure,"staff_note":note});
        let notice = old
            .changed(state, duration)
            .then_some(Notice::SessionAttendance {
                session: &session.key,
                learner: &self.user_id,
            });
        let register = match old.state.as_deref() {
            Some(previous_state) => attendance_register_status(
                previous_state,
                old.register_status.as_deref(),
                state,
                Some(self.status.as_str()),
            ),
            None => Some(self.status.as_str()),
        };
        crate::invoice_repository::course_state_dao::audit(
            db,
            &session.key,
            &self.user_id,
            old.audit()?,
            new.to_string(),
            if previous == 0 {
                "Initial marking"
            } else {
                reason
            },
        )
        .await?;
        if let Some(notice) = notice {
            notice.arm(db, &session.run).await?;
        }
        let mark = dao::Mark {
            session: &session.key,
            user: &self.user_id,
            state,
            minutes: duration,
            status: &self.status,
            arrival,
            departure,
            note,
        };
        let version: i32 = if previous == 0 {
            dao::initial(db, mark).await?
        } else {
            dao::update(
                db,
                mark,
                register,
                previous,
                previous.checked_add(1).ok_or(STALE)?,
            )
            .await?
            .ok_or(STALE)?
        };
        if let Some(notice) = notice {
            notice.emit(db, &session.key).await?;
        }
        Ok(json!({"status":self.status,"version":version,"minutes":duration}))
    }
}
pub(super) async fn save(db: &mut PgConnection, input: Save) -> Result<Value> {
    let session = Session::lock(db, &id(&input.p_run_id)?, id(&input.p_session_id)?).await?;
    let mark = Mark {
        user_id: id(&input.p_user_id)?,
        status: input.p_status,
        arrival_at: json!(input.p_arrival_at),
        departure_at: json!(input.p_departure_at),
        note: input.p_note.unwrap_or_default(),
        reason: input.p_reason.unwrap_or_default(),
        expected_version: input.p_expected_version,
    };
    mark.write(db, &session, false).await
}
pub(super) async fn import(db: &mut PgConnection, input: Import) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    let session = Session::lock(db, &run, id(&input.p_session_id)?).await?;
    let count = input.p_rows.len();
    if !(1..=200).contains(&count) {
        return Err(BAD);
    }
    let mut entries = BTreeMap::new();
    for row in &input.p_rows {
        if !row.is_object() {
            return Err(BAD);
        }
        let mut entry: Mark = serde_json::from_value(row.clone()).map_err(|_| BAD)?;
        entry.user_id = id(&entry.user_id)?;
        let present = match entry.status.as_str() {
            "present" => true,
            "absent" | "excused" => false,
            _ => return Err(BAD),
        };
        bounded(&entry.note, 0, 1000)?;
        bounded(
            &entry.reason,
            if entry.expected_version > 0 { 3 } else { 0 },
            500,
        )?;
        let arrival = timestamp(&entry.arrival_at, true)?;
        let departure = timestamp(&entry.departure_at, true)?;
        if entry.expected_version < 0
            || (!present && (arrival.is_some() || departure.is_some()))
            || arrival.is_some_and(|at| {
                at > session.end
                    || session.start.as_microsecond() - at.as_microsecond() > 3_600_000_000
            })
            || departure.is_some_and(|at| {
                at < session.start
                    || at.as_microsecond() - session.end.as_microsecond() > 3_600_000_000
            })
            || arrival.zip(departure).is_some_and(|(a, d)| d < a)
            || entry.note.contains('\0')
            || entry.reason.contains('\0')
            || entry.status.contains('\0')
            || entries.insert(entry.user_id.clone(), entry).is_some()
        {
            return Err(BAD);
        }
    }
    if !crate::invoice_repository::json_budget::array_fits(&input.p_rows, 350_000) {
        return Err(BAD);
    }
    for entry in entries.into_values() {
        entry.write(db, &session, true).await?;
    }
    audit(
        db,
        "course.attendance_imported",
        &session.key,
        json!({"course_run_id":run,"saved":count}),
    )
    .await?;
    Ok(json!({"saved":count}))
}
