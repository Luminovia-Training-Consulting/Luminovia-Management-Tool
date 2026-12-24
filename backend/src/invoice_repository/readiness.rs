//! Course readiness, teacher confirmations and start coordination.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments,
    canonical::canonical,
    links::{reachable, secure_url},
    parse_uuid_bytes,
    period::{bounded, date, midnight, stamp, utc},
    records::instant,
    training::receipts::{epoch, fingerprint},
};
use jiff::{Timestamp, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet, HashMap};
// Only internal Rust callers can choose a background projection. Both
// query sets use fixed schemas with independent database grants.
#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Facts {
    Account,
    Alerts,
}
use super::activity_dao;
mod read_dao;
use read_dao::Source;
mod batch {
    //! Request-local, single-use rows for a page of already authorized runs.
    //! Each query selects its run UUID as batch_id, preserving the existing
    //! per-course ordering. Never share results across callers or transactions.
    use super::*;

    pub(super) const PAGE: usize = 32;
    const CACHE_ROWS: usize = 4096;
    type Groups = HashMap<String, Vec<PgRow>>;

    pub(super) struct Batch<'a> {
        db: &'a mut PgConnection,
        ids: Vec<String>,
        cached: HashMap<Source, Option<Groups>>,
    }

    impl<'a> Batch<'a> {
        pub(super) fn single(db: &'a mut PgConnection) -> Self {
            Self {
                db,
                ids: Vec::new(),
                cached: HashMap::new(),
            }
        }

        pub(super) fn page(db: &'a mut PgConnection, runs: &[PgRow]) -> Result<Self> {
            let mut batch = Self::single(db);
            if runs.len() > 1 {
                for run in runs {
                    let key: String = run.try_get("id")?;
                    if batch.ids.contains(&key) {
                        return Err(INVALID);
                    }
                    batch.ids.push(key);
                }
            }
            Ok(batch)
        }

        pub(super) async fn rows(&mut self, source: Source, key: &str) -> Result<Vec<PgRow>> {
            self.rows_with_limit(source, key, super::super::MAX_PAYMENTS)
                .await
        }

        pub(super) async fn rows_with_limit(
            &mut self,
            source: Source,
            key: &str,
            limit: usize,
        ) -> Result<Vec<PgRow>> {
            if !self.ids.is_empty() {
                if !self.ids.iter().any(|id| id == key) {
                    return Err(INVALID);
                }
                if !self.cached.contains_key(&source) {
                    let rows = source.load_page(self.db, &self.ids, CACHE_ROWS + 1).await?;
                    // Never serve a partial group. For unusually large result sets
                    // keep the original limit per run, even on multi-course pages.
                    let groups = if rows.len() > CACHE_ROWS {
                        None
                    } else {
                        let mut groups = Groups::new();
                        for row in rows {
                            groups
                                .entry(row.try_get("batch_id")?)
                                .or_default()
                                .push(row);
                        }
                        Some(groups)
                    };
                    self.cached.insert(source, groups);
                }
                if let Some(Some(groups)) = self.cached.get_mut(&source) {
                    let rows = groups.remove(key).unwrap_or_default();
                    if rows.len() > limit {
                        return Err(ReadError::TooLarge);
                    }
                    return Ok(rows);
                }
            }
            let rows = source
                .load_page(self.db, &[key.to_owned()], limit + 1)
                .await?;
            if rows.len() > limit {
                return Err(ReadError::TooLarge);
            }
            Ok(rows)
        }

        pub(super) async fn one(&mut self, source: Source, key: &str) -> Result<Option<PgRow>> {
            let mut rows = self.rows(source, key).await?;
            if rows.len() > 1 {
                return Err(INVALID);
            }
            Ok(rows.pop())
        }
    }
}
use batch::Batch;
mod checklist {
    //! Keep the company checklist deliberately separate from the internal snapshot.
    use super::*;
    fn check(
        code: &str,
        applies: bool,
        done: bool,
        blocking: bool,
        who: &str,
        href: Option<String>,
    ) -> Value {
        json!({"code":code,"applicable":applies,"complete":done,"blocking":blocking,"responsible":who,"href":href})
    }
    fn progress(view: &mut Value, checks: Vec<Value>, overdue: bool, finished: bool) {
        let mut total = 0;
        let mut done = 0;
        let mut blocked = false;
        for item in &checks {
            if item["applicable"] == true {
                total += 1;
                if item["complete"] == true {
                    done += 1
                } else if item["blocking"] == true {
                    blocked = true
                }
            }
        }
        view["status"] = json!(if done == total {
            if finished { "completed" } else { "ready" }
        } else if blocked || overdue {
            "blocked"
        } else {
            "attention_required"
        });
        view["percentage"] = json!((done * 100 + total / 2) / total.max(1));
        view["applicable_count"] = json!(total);
        view["completed_count"] = json!(done);
        view["checks"] = Value::Array(checks);
    }
    fn defaults(internal: bool) -> Value {
        json!({"version":0,"materials_required":internal,"customer_required":internal,"contact_required":true,"agreement_required":internal,"instructions_required":false,"instructions":"","instruction_version":1,"meeting_url":"","preparation_deadline":null,"sessions_confirmed":false})
    }
    async fn exam(batch: &mut Batch<'_>, key: &str) -> Result<ExamDecision> {
        let row = batch.one(Source::Exam, key).await?.ok_or(INVALID)?;
        let rows = batch.rows(Source::Papers, key).await?;
        let paper = crate::invoice_repository::exam_papers::available(rows, key)?;
        ExamDecision::read(&row, paper)
    }

    #[derive(Default)]
    struct Team {
        assigned: bool,
        own: bool,
        prepared: bool,
        access: bool,
        has_outline: bool,
        outlines_complete: bool,
        days: Vec<Value>,
        members: Vec<Value>,
        access_checks: Vec<Value>,
        outlines: Vec<Value>,
    }
    async fn team(
        batch: &mut Batch<'_>,
        key: &str,
        a: &Actor,
        delivery: &Value,
        open: bool,
        scope: Facts,
    ) -> Result<Team> {
        let days = schedule::days_with(batch, key, scope).await?;
        let assigned = !days.is_empty();
        let mut team = Team {
            assigned,
            own: days.contains_key(&a.key),
            prepared: assigned,
            access: assigned,
            outlines_complete: assigned,
            ..Team::default()
        };
        let mut receipts = HashMap::<(String, String), String>::new();
        for row in batch.rows(Source::Prepared(scope), key).await? {
            receipts.insert((row.try_get(0)?, row.try_get(1)?), row.try_get(2)?);
        }
        let people = batch.rows(Source::People(scope), key).await?;
        if people.len() != days.len() {
            return Err(INVALID);
        }
        for person in people {
            let who: &str = person.try_get(0)?;
            let display: &str = person.try_get(1)?;
            let mine = who == a.key;
            let visible = mine || a.manager;
            let schedule = days.get(who).ok_or(INVALID)?;
            for (day, hash) in schedule {
                let confirmed = receipts.get(&(who.to_string(), day.clone())) == Some(hash);
                team.prepared &= confirmed;
                if visible {
                    team.days.push(json!({"lecturer_id":who,"display_name":display,"day":day,"schedule_key":hash,"prepared":confirmed}));
                }
            }
            let expected = schedule::access_key(delivery, schedule);
            let prepared =
                expected.is_some() && person.try_get::<Option<&str>, _>(7)? == expected.as_deref();
            team.access &= prepared;
            let file: bool = person.try_get(3)?;
            team.has_outline |= file;
            team.outlines_complete &= file;
            if visible {
                team.access_checks.push(
                json!({"id":who,"display_name":display,"access_key":expected,"prepared":prepared}),
            );
                let document = if file {
                    json!({"version_id":person.try_get::<&str,_>(5)?,"name":person.try_get::<&str,_>(6)?})
                } else {
                    Value::Null
                };
                team.outlines.push(json!({"lecturer_id":who,"display_name":display,"revision":person.try_get::<Option<i32>,_>(4)?.unwrap_or_default(),"can_upload":mine&&open,"document":document}));
            }
            team.members.push(
            json!({"id":who,"display_name":display,"acknowledged":person.try_get::<bool,_>(2)?}),
        );
        }
        team.days
            .sort_by(|x, y| x["day"].as_str().cmp(&y["day"].as_str()));
        Ok(team)
    }
    pub(super) async fn snapshot(
        batch: &mut Batch<'_>,
        a: &Actor,
        course: &Value,
        summary: bool,
    ) -> Result<Value> {
        snapshot_with(batch, a, course, summary, None).await
    }
    pub(super) async fn snapshot_with(
        batch: &mut Batch<'_>,
        a: &Actor,
        course: &Value,
        summary: bool,
        alert: Option<(Value, ExamDecision)>,
    ) -> Result<Value> {
        let scope = if alert.is_some() {
            Facts::Alerts
        } else {
            Facts::Account
        };
        let key = course["id"].as_str().ok_or(INVALID)?;
        let start = time(&course["starts_at"])?;
        let finish = time(&course["ends_at"])?;
        let prior = start
            .map(|s| {
                Timestamp::from_microsecond(s.as_microsecond() - 86_400_000_000)
                    .map_err(|_| INVALID)
            })
            .transpose()?;
        let deadline = prior
            .into_iter()
            .chain(time(&course["preparation_deadline"])?)
            .min();
        let overdue = deadline.is_some_and(|d| d <= a.now);
        let finished = finish.is_some_and(|d| d <= a.now);
        let open = finish.is_some_and(|d| d > a.now);
        let delivery = schedule::delivery_with(batch, key, scope).await?;
        let delivered = delivery["ready"] == true;
        let contact = schedule::contact_ready(&schedule::contact_with(batch, key, scope).await?);
        let company_manager = course["company_manager"] == true;
        let can_manage = a.manager || company_manager;
        let mut view = json!({"id":key,"title":course["title"],"organisation_name":course["organisation_name"],"time_zone":course["time_zone"],"delivery_type":course["delivery_type"],"venue":"","meeting_url":"","starts_at":course["starts_at"],"ends_at":course["ends_at"],"as_of":utc(a.now),"effective_deadline":deadline.map(utc),"can_manage":can_manage,"can_acknowledge":false,"tasks":[],"lecturers":[],"responsible_people":[],"documents":[],"jobs":[]});
        if course["company_only"] == true {
            view["company_preparation"] = json!(true);
            view["settings"] = defaults(false);
            let _ = course["organisation_id"].as_str().ok_or(INVALID)?;
            progress(
                &mut view,
                vec![
                    check(
                        "delivery",
                        true,
                        delivered,
                        false,
                        "company",
                        Some(format!("/courses/{key}/workspace#course-overview")),
                    ),
                    check(
                        "contact",
                        true,
                        contact,
                        false,
                        "company",
                        Some("/courses".to_owned()),
                    ),
                ],
                overdue,
                finished,
            );
            return Ok(view);
        }
        if company_manager {
            view["company_preparation"] = json!(true);
        }
        let (mut settings, decision) = if let Some(inputs) = alert {
            inputs
        } else {
            let settings = batch
                .one(Source::Settings, key)
                .await?
                .as_ref()
                .map(|row| facts::settings(row, scope))
                .transpose()?
                .unwrap_or_else(|| defaults(true));
            (settings, exam(batch, key).await?)
        };
        let (staffed, confirmed) = schedule::staffing(batch, key, &settings, scope).await?;
        let team = team(batch, key, a, &delivery, open, scope).await?;
        let task_rows = if matches!(scope, Facts::Account) {
            batch.rows(Source::Tasks, key).await?
        } else {
            Vec::new()
        };
        let mut has_required_task = false;
        let mut required_tasks_complete = true;
        for row in &task_rows {
            if row.try_get::<Option<&str>, _>("archived_at")?.is_some() {
                continue;
            }
            if row.try_get::<bool, _>("required")? {
                has_required_task = true;
                if row.try_get::<Option<&str>, _>("completed_at")?.is_none() {
                    required_tasks_complete = false;
                }
            }
        }
        let company = !course["organisation_id"].is_null();
        progress(
            &mut view,
            vec![
                check(
                    "exam",
                    true,
                    decision.ready(),
                    false,
                    if team.assigned {
                        "lecturer"
                    } else {
                        "management"
                    },
                    None,
                ),
                check(
                    "teaching_outline",
                    team.assigned && (open || team.has_outline),
                    team.outlines_complete,
                    false,
                    "lecturer",
                    None,
                ),
                check(
                    "delivery",
                    true,
                    delivered,
                    true,
                    if company { "company" } else { "management" },
                    if a.manager {
                        Some(format!("/courses?editRun={key}&focus=delivery"))
                    } else if company_manager {
                        Some(format!("/courses?run={key}&view=course&section=delivery"))
                    } else {
                        None
                    },
                ),
                check(
                    "instructions",
                    team.assigned,
                    team.prepared,
                    false,
                    "lecturer",
                    None,
                ),
                check(
                    "sessions",
                    true,
                    confirmed,
                    false,
                    "management",
                    (a.manager && !staffed).then(|| format!("/courses?run={key}&focus=staffing")),
                ),
                check(
                    "contact",
                    company && settings["contact_required"] != false,
                    contact,
                    false,
                    "company",
                    can_manage.then(|| format!("/courses/{key}/workspace#course-overview")),
                ),
                check(
                    "access",
                    team.assigned,
                    delivered && team.access,
                    false,
                    "lecturer",
                    None,
                ),
                check(
                    "tasks",
                    has_required_task,
                    required_tasks_complete,
                    false,
                    "assignee",
                    None,
                ),
            ],
            overdue,
            finished,
        );
        view["prepared_days"] = Value::Array(team.days);
        if summary {
            return Ok(view);
        }
        let platform = delivery["company_platform"] == true;
        let customer = course["customer"] == true;
        if customer && course["delivery_type"] == "onsite" {
            view["venue"] = delivery["venue"].clone()
        }
        if customer && !platform {
            let link = ["readiness_link", "meeting_link", "venue"]
                .iter()
                .filter_map(|field| delivery[*field].as_str())
                .find(|s| secure_url(s))
                .unwrap_or_default();
            view["meeting_url"] = json!(link);
        } else {
            settings["meeting_url"] = json!("")
        }
        for k in ["confirmed_schedule", "confirmed_staffing"] {
            settings.as_object_mut().ok_or(INVALID)?.remove(k);
        }
        settings["sessions_confirmed"] = json!(confirmed);
        view["settings"] = settings;
        view["staffed"] = json!(staffed);
        view["can_acknowledge"] = json!(a.lecturer && team.own);
        view["company_platform"] = json!(platform);
        view["exam_decision"] = decision.view(open && (a.manager || team.own));
        view["access_checks"] = Value::Array(team.access_checks);
        view["teaching_outlines"] = Value::Array(team.outlines);
        if can_manage {
            let mut people = team.members.clone();
            if !people.iter().any(|person| person["id"] == a.key) {
                people.push(json!({"id":a.key,"display_name":a.name}));
            }
            view["responsible_people"] = Value::Array(people);
        }
        view["lecturers"] = Value::Array(team.members);
        facts::details(batch, key, a, can_manage, task_rows, &mut view).await?;
        Ok(view)
    }
}
pub(crate) mod confirmations;
mod facts {
    //! Construct API and journal snapshots from a fixed set of authorized facts.
    //! Explicit field lists keep later storage-only columns out of responses.
    use super::*;

    fn timestamp(row: &PgRow, name: &str) -> Result<Option<String>> {
        row.try_get::<Option<&str>, _>(name)?
            .map(instant)
            .transpose()
    }

    pub(super) type Windows = HashMap<String, (Timestamp, Timestamp)>;

    pub(super) async fn windows(db: &mut PgConnection, runs: &[PgRow]) -> Result<Windows> {
        let mut times = Windows::new();
        for page in runs.chunks(256) {
            let keys = page
                .iter()
                .map(|r| r.try_get::<&str, _>("id"))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            read_dao::windows(db, &keys, |row| {
                let id: &str = row.try_get("course_run_id")?;
                let start = stamp(row.try_get("starts_at")?)?;
                let end = stamp(row.try_get("ends_at")?)?;
                if let Some(window) = times.get_mut(id) {
                    window.0 = window.0.min(start);
                    window.1 = window.1.max(end);
                } else {
                    times.insert(id.to_owned(), (start, end));
                }
                Ok(())
            })
            .await?;
        }
        Ok(times)
    }

    pub(super) fn run(times: &Windows, row: &PgRow) -> Result<Value> {
        let window = times.get(row.try_get::<&str, _>("id")?);
        Ok(json!({
            "id":row.try_get::<&str,_>("id")?,
            "title":row.try_get::<&str,_>("title")?,
            "time_zone":row.try_get::<&str,_>("time_zone")?,
            "organisation_id":row.try_get::<Option<&str>,_>("organisation_id")?,
            "organisation_name":row.try_get::<Option<&str>,_>("organisation_name")?,
            "customer":row.try_get::<bool,_>("customer")?,
            "company_only":row.try_get::<bool,_>("company_only")?,
            "delivery_type":row.try_get::<&str,_>("delivery_type")?,
            "starts_at":window.map(|w|utc(w.0)),
            "ends_at":window.map(|w|utc(w.1)),
            "preparation_deadline":timestamp(row,"preparation_deadline")?,
        }))
    }
    pub(super) fn policy(row: &PgRow) -> Result<Value> {
        Ok(json!({
            "responsible":row.try_get::<Option<&str>,_>("responsible")?,
            "backup":row.try_get::<Option<&str>,_>("backup")?,
            "responsible_id":row.try_get::<Option<&str>,_>("responsible_id")?,
            "backup_id":row.try_get::<Option<&str>,_>("backup_id")?,
            "version":row.try_get::<Option<i32>,_>("version")?.unwrap_or_default(),
        }))
    }
    pub(super) fn session(row: &PgRow) -> Result<Value> {
        Ok(json!({
            "id":row.try_get::<&str,_>("id")?,
            "claim_id":row.try_get::<&str,_>("claim_id")?,
            "job_id":row.try_get::<&str,_>("job_id")?,
            "title":row.try_get::<&str,_>("title")?,
            "time_zone":row.try_get::<&str,_>("time_zone")?,
            "delivery_type":row.try_get::<&str,_>("delivery_type")?,
            "starts_at":timestamp(row,"starts_at")?,
            "ends_at":timestamp(row,"ends_at")?,
            "customer":row.try_get::<bool,_>("customer")?,
            "customer_name":row.try_get::<Option<&str>,_>("customer_name")?,
            "location":row.try_get::<Option<&str>,_>("location")?,
            "course_run_id":row.try_get::<Option<&str>,_>("course_run_id")?,
            "course_materials_available":row.try_get::<bool,_>("materials")?,
            "preparation":{
                "materials_ready":row.try_get::<Option<bool>,_>("materials_ready")?.unwrap_or_default(),
                "location_ready":row.try_get::<Option<bool>,_>("location_ready")?.unwrap_or_default(),
                "contact_ready":row.try_get::<Option<bool>,_>("contact_ready")?.unwrap_or_default(),
                "version":row.try_get::<Option<i32>,_>("version")?.unwrap_or_default(),
            }
        }))
    }
    pub(super) fn settings(row: &PgRow, scope: Facts) -> Result<Value> {
        let mut value = json!({
            "confirmed_schedule":row.try_get::<Option<&str>,_>("confirmed_schedule")?,
            "confirmed_staffing":row.try_get::<Option<&str>,_>("confirmed_staffing")?,
        });
        if matches!(scope, Facts::Account) {
            value["version"] = json!(row.try_get::<i32, _>("version")?);
            value["instruction_version"] = json!(row.try_get::<i32, _>("instruction_version")?);
            for field in ["instructions", "meeting_url"] {
                value[field] = json!(row.try_get::<&str, _>(field)?);
            }
            for field in [
                "materials_required",
                "customer_required",
                "contact_required",
                "agreement_required",
                "instructions_required",
            ] {
                value[field] = json!(row.try_get::<bool, _>(field)?);
            }
            value["preparation_deadline"] = json!(timestamp(row, "preparation_deadline")?);
        }
        Ok(value)
    }

    pub(super) fn settings_record(row: &PgRow) -> Result<Value> {
        let mut value = settings(row, Facts::Account)?;
        value["course_run_id"] = json!(row.try_get::<&str, _>("course_run_id")?);
        value["confirmed_by"] = json!(row.try_get::<Option<&str>, _>("confirmed_by")?);
        value["confirmed_at"] = json!(timestamp(row, "confirmed_at")?);
        value["updated_at"] = json!(timestamp(row, "updated_at")?);
        Ok(value)
    }

    fn task(row: &PgRow) -> Result<Value> {
        let completed_at = timestamp(row, "completed_at")?;
        let archived_at = timestamp(row, "archived_at")?;
        let status = if archived_at.is_some() {
            "cancelled"
        } else if completed_at.is_some() {
            "prepared"
        } else {
            "open"
        };
        Ok(json!({
            "id":row.try_get::<&str,_>("id")?,
            "title":row.try_get::<&str,_>("title")?,
            "required":row.try_get::<bool,_>("required")?,
            "responsible_user_id":row.try_get::<&str,_>("responsible_user_id")?,
            "due_at":timestamp(row,"due_at")?,
            "completed_at":completed_at,
            "archived_at":archived_at,
            "status":status,
            "version":row.try_get::<i32,_>("version")?,
        }))
    }
    pub(super) fn task_record(row: &PgRow) -> Result<Value> {
        let mut value = task(row)?;
        value["course_run_id"] = json!(row.try_get::<&str, _>("course_run_id")?);
        value["completed_by"] = json!(row.try_get::<Option<&str>, _>("completed_by")?);
        value["created_at"] = json!(timestamp(row, "created_at")?);
        Ok(value)
    }

    pub(super) async fn details(
        batch: &mut Batch<'_>,
        key: &str,
        a: &Actor,
        can_manage: bool,
        task_rows: Vec<PgRow>,
        view: &mut Value,
    ) -> Result<()> {
        let mut tasks = Vec::new();
        for row in task_rows {
            let mut item = task(&row)?;
            item["responsible_name"] = json!(row.try_get::<&str, _>("responsible_name")?);
            item["can_complete"] = json!(can_manage || item["responsible_user_id"] == a.key);
            tasks.push(item);
        }
        view["tasks"] = Value::Array(tasks);
        let mut jobs = Vec::new();
        for row in batch.rows(Source::Jobs, key).await? {
            jobs.push(json!({"id":row.try_get::<&str,_>(0)?,"title":row.try_get::<&str,_>(1)?}));
        }
        view["jobs"] = Value::Array(jobs);
        let mut documents = Vec::new();
        for row in batch.rows(Source::Documents, key).await? {
            documents.push(json!({"id":row.try_get::<&str,_>(0)?,"name":row.try_get::<&str,_>(1)?,"job_id":row.try_get::<&str,_>(2)?}));
        }
        view["documents"] = Value::Array(documents);
        Ok(())
    }
}
pub(crate) mod meeting;
pub(crate) mod planning;
mod schedule {
    //! Reproduce the change detectors recorded by earlier course checklists.
    use super::*;
    type Schedule = BTreeMap<String, String>;
    pub(super) type Days = BTreeMap<String, Schedule>;
    pub(super) async fn days(db: &mut PgConnection, run: &str) -> Result<Days> {
        days_with(&mut Batch::single(db), run, Facts::Account).await
    }
    pub(super) async fn days_with(batch: &mut Batch<'_>, run: &str, scope: Facts) -> Result<Days> {
        let mut slots = BTreeMap::<(String, String), BTreeMap<String, String>>::new();
        let mut count = 0;
        for r in batch.rows(Source::Allocations(scope), run).await? {
            let who: &str = r.try_get(0)?;
            let slot: &str = r.try_get(1)?;
            let start = stamp(r.try_get(2)?)?;
            let end = stamp(r.try_get(3)?)?;
            let zone = TimeZone::get(r.try_get(4)?).map_err(|_| INVALID)?;
            let (mut day, until) =
                crate::invoice_repository::period::teaching_dates(&zone, start, end)?;
            let label = format!("{slot}:{}:{}", epoch(start), epoch(end));
            while day <= until {
                count += 1;
                if count > crate::invoice_repository::MAX_PAYMENTS {
                    return Err(ReadError::TooLarge);
                }
                slots
                    .entry((who.into(), day.to_string()))
                    .or_default()
                    .insert(slot.into(), label.clone());
                if day == until {
                    break;
                }
                day = day.tomorrow().map_err(|_| INVALID)?;
            }
        }
        let mut result = Days::new();
        for ((person, day), labels) in slots {
            result.entry(person).or_default().insert(
                day,
                fingerprint(&labels.into_values().collect::<Vec<_>>().join(",")),
            );
        }
        Ok(result)
    }
    pub(super) fn access_key(delivery: &Value, days: &Schedule) -> Option<String> {
        if days.is_empty() || delivery["ready"] != true {
            return None;
        }
        let days = days
            .iter()
            .map(|(day, key)| format!("{day}:{key}"))
            .collect::<Vec<_>>()
            .join(",");
        Some(fingerprint(&format!("{}:{days}", canonical(delivery))))
    }
    pub(super) async fn delivery(db: &mut PgConnection, run: &str) -> Result<Value> {
        delivery_with(&mut Batch::single(db), run, Facts::Account).await
    }
    pub(super) async fn delivery_with(
        batch: &mut Batch<'_>,
        run: &str,
        scope: Facts,
    ) -> Result<Value> {
        let r = batch
            .one(Source::Delivery(scope), run)
            .await?
            .ok_or(DENIED)?;
        let zone: &str = r.try_get(0)?;
        let mode: &str = r.try_get(1)?;
        let venue: Option<&str> = r.try_get(2)?;
        let custom = r.try_get::<Option<&str>, _>(3)?.unwrap_or_default();
        let meeting = r.try_get::<Option<&str>, _>(4)?.unwrap_or_default();
        let company = r.try_get::<Option<bool>, _>(5)?.unwrap_or_default();
        let mut sessions = Vec::new();
        let ready = if let Some(raw) = r.try_get::<Option<&str>, _>(6)? {
            let defaults = decode(raw)?;
            let enabled: bool = r.try_get(7)?;
            let mut complete = true;
            for row in batch.rows(Source::Overrides(scope), run).await? {
                let mut config = defaults.clone();
                let fields = config.as_object_mut().ok_or(INVALID)?;
                if enabled && let Some(data) = row.try_get::<Option<&str>, _>(1)? {
                    let Value::Object(delta) = decode(data)? else {
                        return Err(INVALID);
                    };
                    fields.extend(delta);
                }
                if company {
                    for k in ["meeting_url", "meeting_id", "meeting_access"] {
                        fields.remove(k);
                    }
                    fields.insert("meeting_platform".into(), json!("company"));
                }
                let mode = config["mode"].as_str();
                complete &= (!matches!(mode, Some("onsite" | "hybrid"))
                    || config["venue"].is_object())
                    && (!matches!(mode, Some("online" | "hybrid"))
                        || config["meeting_platform"] == "company"
                        || config["meeting_url"].as_str().is_some_and(secure_url));
                sessions.push(json!([row.try_get::<&str, _>(0)?, config]));
            }
            // Canonical UUID text sorts in the same order as UUID bytes.
            sessions.sort_unstable_by(|a, b| a[0].as_str().cmp(&b[0].as_str()));
            complete
        } else if mode == "online" {
            company || secure_url(custom) || secure_url(meeting) || venue.is_some_and(secure_url)
        } else {
            venue.is_some_and(|s| !s.trim_matches(' ').is_empty())
        };
        Ok(
            json!({"zone":zone,"mode":mode,"venue":venue,"readiness_link":custom,"meeting_link":meeting,"company_platform":company,"ready":ready,"sessions":sessions}),
        )
    }
    pub(super) async fn staffing(
        batch: &mut Batch<'_>,
        run: &str,
        settings: &Value,
        scope: Facts,
    ) -> Result<(bool, bool)> {
        let Some(receipt) = receipt(batch, run, scope).await? else {
            return Ok((false, false));
        };
        Ok((
            receipt.complete,
            receipt.matches(
                settings["confirmed_schedule"].as_str(),
                settings["confirmed_staffing"].as_str(),
            ),
        ))
    }

    pub(super) async fn receipt(
        batch: &mut Batch<'_>,
        run: &str,
        scope: Facts,
    ) -> Result<Option<crate::invoice_repository::staffing::Receipt>> {
        // One snapshot, one copy of each fact. Avoid multiplying parallel
        // sessions by all possible positions and allocations on the server.
        const MAX: usize = crate::invoice_repository::MAX_PAYMENTS;
        let rows = batch
            .rows_with_limit(Source::Staffing(scope), run, 3 * MAX)
            .await?;
        let mut coverage = crate::invoice_repository::staffing::Coverage::default();
        for row in &rows {
            let start: &str = row.try_get(2)?;
            let end: &str = row.try_get(3)?;
            let time = (stamp(start)?, stamp(end)?);
            match row.try_get::<&str, _>(0)? {
                "session" => coverage.session(row.try_get(1)?, time, start, end)?,
                "position" => coverage.position(row.try_get(4)?, time, row.try_get(1)?),
                "assignment" => coverage.assignment(row.try_get(4)?, time, row.try_get(5)?),
                _ => return Err(INVALID),
            }
        }
        coverage.receipt()
    }

    pub(super) fn contact_ready(v: &Value) -> bool {
        let field = |name: &str| v[name].as_str().unwrap_or_default();
        reachable(field("name"), field("email"), field("phone"))
    }
    #[derive(Default)]
    struct ContactChoice {
        count: usize,
        own: Option<Value>,
        configured: bool,
        selected: Option<Value>,
        available: Option<Value>,
        ambiguous: bool,
    }

    impl ContactChoice {
        fn add(&mut self, r: &PgRow) -> Result<()> {
            self.count += 1;
            if self.count > super::super::MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
            if self.own.is_some() {
                return Ok(());
            }
            let key: Option<&str> = r.try_get(0)?;
            let data = json!({"name":r.try_get::<Option<&str>,_>(1)?,"email":r.try_get::<Option<&str>,_>(2)?,"phone":r.try_get::<Option<&str>,_>(3)?});
            if key == r.try_get::<Option<&str>, _>(4)? {
                self.own = Some(data);
            } else if r.try_get::<Option<&str>, _>(5)?.is_some() {
                self.configured = true;
                if key == r.try_get::<Option<&str>, _>(6)? {
                    self.selected = Some(data);
                }
            } else if contact_ready(&data) && self.available.replace(data).is_some() {
                self.ambiguous = true;
            }
            Ok(())
        }
        fn resolve(self) -> Value {
            if let Some(data) = self.own {
                data
            } else if self.configured {
                self.selected.unwrap_or_default()
            } else if self.ambiguous {
                Value::Null
            } else {
                self.available.unwrap_or_default()
            }
        }
    }

    pub(super) async fn contacts(
        db: &mut PgConnection,
        runs: &[&str],
    ) -> Result<HashMap<String, Value>> {
        let mut choices = HashMap::<String, ContactChoice>::with_capacity(runs.len());
        if !runs.is_empty() {
            read_dao::contacts(db, runs, |row| {
                choices.entry(row.try_get(7)?).or_default().add(&row)
            })
            .await?;
        }
        Ok(choices
            .into_iter()
            .map(|(key, choice)| (key, choice.resolve()))
            .collect())
    }

    pub(super) async fn contact_with(
        batch: &mut Batch<'_>,
        run: &str,
        scope: Facts,
    ) -> Result<Value> {
        let mut choice = ContactChoice::default();
        for r in batch.rows(Source::Contacts(scope), run).await? {
            choice.add(&r)?;
        }
        Ok(choice.resolve())
    }
}
pub(super) async fn confirmation_receipt(
    db: &mut PgConnection,
    run: &str,
) -> Result<(String, String)> {
    let receipt = schedule::receipt(&mut Batch::single(db), run, Facts::Account)
        .await?
        .ok_or(BAD)?;
    Ok((receipt.schedule, receipt.staffing))
}

pub(crate) mod tasks;
pub(crate) mod teaching;
pub(crate) mod work_edit;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
 READINESS_ROUTES,ReadinessRequest,readiness;
 Instructions(tasks::Instructions),"acknowledge_course_instructions",true,tasks::acknowledge;
 Issue(tasks::Issue),"acknowledge_training_issue",true,tasks::issue;
 Escalate(tasks::Escalate),"escalate_training_issue",true,tasks::escalate;
 SaveTask(work_edit::Save),"save_work_task",true,work_edit::save;
 Readiness(Course),"course_readiness",false,planning::read;
 Planning(Course),"course_start_planning",false,planning::planning;
 Responsibility(planning::Assign),"set_course_start_responsibility",true,planning::assign;
 Platform(meeting::Platform),"set_course_company_platform",true,meeting::platform;
 Link(meeting::Link),"set_course_meeting_link",true,meeting::link;
 Access(confirmations::Access),"set_course_access_prepared",true,confirmations::access;
 Day(confirmations::Day),"mark_course_day_prepared",true,confirmations::day;
 Complete(tasks::Complete),"complete_readiness_task",true,tasks::complete;
 Task(tasks::Task),"save_readiness_task",true,tasks::save;
 Settings(tasks::Settings),"save_readiness_settings",true,tasks::settings;
 Teaching(Empty),"teaching_day",false,teaching::day;
 Preparation(teaching::Preparation),"save_teaching_preparation",true,teaching::prepare;
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReadinessEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReadinessCourseInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Course {
    p_course_run_id: Option<String>,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn time(v: &Value) -> Result<Option<Timestamp>> {
    if v.is_null() || v == "" {
        return Ok(None);
    }
    Ok(Some(v.as_str().ok_or(BAD)?.parse().map_err(|_| BAD)?))
}
struct Actor {
    key: String,
    name: String,
    manager: bool,
    lecturer: bool,
    now: Timestamp,
    zone: String,
}
async fn actor(db: &mut PgConnection) -> Result<Actor> {
    let (key, name, manager, lecturer, zone) = read_dao::actor(db).await?;
    Ok(Actor {
        key,
        name,
        manager,
        lecturer,
        zone,
        now: Timestamp::now(),
    })
}
/// One decision for the dashboard, the editable checklist and the alert worker.
pub(super) struct ExamDecision {
    state: &'static str,
    version: i32,
}
impl ExamDecision {
    pub(super) fn read(row: &PgRow, paper: bool) -> Result<Self> {
        let required: Option<bool> = row.try_get("required")?;
        let decision: Option<i32> = row.try_get("without_exam_version")?;
        let version: Option<i32> = row.try_get("version")?;
        let state = if crate::invoice_repository::exam_papers::prepared(row, paper)? {
            "prepared"
        } else if required == Some(true) {
            "required"
        } else if decision.is_some() && decision == version {
            "none"
        } else {
            "undecided"
        };
        Ok(Self {
            state,
            version: version.unwrap_or_default(),
        })
    }

    pub(super) fn ready(&self) -> bool {
        matches!(self.state, "prepared" | "none")
    }

    fn view(&self, can_confirm: bool) -> Value {
        json!({"state":self.state,"version":self.version,"can_confirm_none":can_confirm && self.state=="undecided"})
    }
}

/// Only the maintenance login can read the single locked background run.
/// Neither its raw facts nor its checklist leave this module.
pub async fn course_start_ready(db: &mut PgConnection, key: &str, now: Timestamp) -> Result<bool> {
    // All three projections are scoped to the same locked target. Missing
    // fingerprints cannot match a schedule, so skip the expensive team reads.
    let row = read_dao::alert(db, key).await?;
    let paper = super::exam_papers::Scope::Alert.available(db, key).await?;
    let exam = ExamDecision::read(&row, paper)?;
    let settings = facts::settings(&row, Facts::Alerts)?;
    if !exam.ready()
        || settings["confirmed_schedule"].is_null()
        || settings["confirmed_staffing"].is_null()
    {
        return Ok(false);
    }
    let end = read_dao::end(db, key).await?.ok_or(INVALID)?;
    let course = json!({"id":key,"organisation_id":row.try_get::<Option<&str>,_>(0)?,
        "starts_at":stamp(row.try_get(1)?)?.to_string(),"ends_at":end.to_string(),
        "preparation_deadline":row.try_get::<Option<&str>,_>(2)?.map(stamp).transpose()?.map(|t|t.to_string())});
    let background = Actor {
        key: String::new(),
        name: String::new(),
        manager: false,
        lecturer: false,
        now,
        zone: String::new(),
    };
    let view = checklist::snapshot_with(
        &mut Batch::single(db),
        &background,
        &course,
        true,
        Some((settings, exam)),
    )
    .await?;
    Ok(matches!(
        view["status"].as_str(),
        Some("ready" | "completed")
    ))
}
async fn account(db: &mut PgConnection) -> Result<Actor> {
    read_dao::lock(db).await?;
    actor(db).await
}
use read_dao::{audit, target};
pub(super) async fn save_task_in_transaction(db: &mut PgConnection, args: Value) -> Result<Value> {
    work_edit::save(db, serde_json::from_value(args).map_err(|_| BAD)?).await
}

type BusinessHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn readiness_business_hooks() -> &'static [BusinessHook] {
    static HOOKS: std::sync::LazyLock<[BusinessHook; 3]> = std::sync::LazyLock::new(|| {
        [
            (
                "private.course_readiness_tasks",
                "id",
                "all",
                tasks::task_signatures(),
            ),
            (
                "private.course_meeting_links",
                "course_run_id",
                "all",
                meeting::signatures(),
            ),
            (
                "private.work_tasks",
                "id",
                "operations_task",
                work_edit::signatures(),
            ),
        ]
    });
    &*HOOKS
}

pub fn readiness_state_statements(table: &str) -> &'static [&'static str] {
    match table {
        "course_start_policies" => planning::signatures(),
        "course_readiness_settings" => tasks::settings_signatures(),
        _ => &[],
    }
}
