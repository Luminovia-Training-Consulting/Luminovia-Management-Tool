pub(super) mod dao;
pub(super) mod delivery {
    use super::{BTreeMap, Course, ReadError, Value, dao::Settings, json};

    pub(in crate::invoice_repository::training) use crate::invoice_repository::links::secure_url;
    pub(in crate::invoice_repository::training) fn complete(config: &Value) -> bool {
        let mode = config["mode"].as_str();
        (!matches!(mode, Some("onsite" | "hybrid")) || config["venue"].is_object())
            && (!matches!(mode, Some("online" | "hybrid"))
                || config["meeting_platform"] == "company"
                || config["meeting_url"].as_str().is_some_and(secure_url))
    }
    pub(in crate::invoice_repository::training) fn parse(raw: &str) -> Result<Value, ReadError> {
        let value: Value = serde_json::from_str(raw).map_err(|_| ReadError::Invalid)?;
        if value.is_object() {
            Ok(value)
        } else {
            Err(ReadError::Invalid)
        }
    }
    pub(super) fn snapshot(
        settings: &Settings,
        course: &Course,
        overrides: &BTreeMap<String, String>,
    ) -> Result<Value, ReadError> {
        let venue = settings.venue.as_deref();
        let company = settings.company_platform.unwrap_or_default();
        let link = settings.url.as_deref().unwrap_or_default();
        let custom = settings.meeting_url.as_deref().unwrap_or_default();
        let mode = settings.delivery_type.as_str();
        let mut sessions = vec![];
        let ready = if let Some(raw) = settings.defaults.as_deref() {
            let defaults = parse(raw)?;
            let enabled = settings.overrides_enabled.ok_or(ReadError::Invalid)?;
            let mut valid = true;
            for id in course.slots.keys() {
                let config = effective(
                    &defaults,
                    overrides.get(id).map(String::as_str),
                    enabled,
                    company,
                )?;
                valid &= complete(&config);
                sessions.push(json!([id, config]));
            }
            valid
        } else if mode == "online" {
            company || secure_url(custom) || secure_url(link) || venue.is_some_and(secure_url)
        } else {
            venue.is_some_and(|s| !s.trim_matches(' ').is_empty())
        };
        Ok(json!({"zone":settings.time_zone,"mode":mode,"venue":venue,
 "readiness_link":custom,"meeting_link":link,"company_platform":company,"ready":ready,"sessions":sessions}))
    }
    pub(super) use crate::invoice_repository::canonical::canonical;
    pub(in crate::invoice_repository::training) fn effective(
        defaults: &Value,
        overrides: Option<&str>,
        enabled: bool,
        company: bool,
    ) -> Result<Value, ReadError> {
        let mut config = defaults.clone();
        let obj = config.as_object_mut().ok_or(ReadError::Invalid)?;
        if enabled && let Some(text) = overrides {
            let Value::Object(fields) = parse(text)? else {
                return Err(ReadError::Invalid);
            };
            obj.extend(fields);
        }
        if company {
            for key in ["meeting_url", "meeting_id", "meeting_access"] {
                obj.remove(key);
            }
            obj.insert("meeting_platform".into(), json!("company"));
        }
        Ok(config)
    }
}
use super::{
    BTreeMap, HashMap, HashSet, PgConnection, PgRow, ReadError, TimeZone, Timestamp, Value, json,
    operations::Course,
    receipts::{epoch, fingerprint},
    stamp,
};
use dao::{Bundle, ContactRow, Settings};
#[derive(Default)]
struct Contact {
    own: Option<bool>,
    default: Option<bool>,
    reachable: usize,
}
impl Contact {
    fn add(&mut self, row: &ContactRow) {
        let usable = crate::invoice_repository::links::reachable(
            row.name.as_deref().unwrap_or_default(),
            row.email.as_deref().unwrap_or_default(),
            row.phone.as_deref().unwrap_or_default(),
        );
        if row.id == row.own_id {
            self.own = Some(usable);
        }
        if row.configured.is_some() {
            self.default.get_or_insert(false);
            if row.id == row.default_id {
                self.default = Some(usable);
            }
        }
        self.reachable += usize::from(usable);
    }
    fn ready(&self) -> bool {
        self.own.or(self.default).unwrap_or(self.reachable == 1)
    }
}
type SlotKey = (Timestamp, Timestamp);
type SlotLinks = HashMap<(String, SlotKey), HashSet<Option<String>>>;
pub(super) struct Checks {
    settings: Settings,
    contact: Contact,
    prepared: HashMap<(String, String), String>,
    access: HashMap<String, String>,
    overrides: BTreeMap<String, String>,
    outlines: HashSet<String>,
    links: SlotLinks,
    paper: bool,
}
impl Checks {
    fn exam_ready(&self) -> bool {
        let prepared = self.settings.written
            || self.settings.required.unwrap_or(true) && (self.settings.timed || self.paper);
        prepared
            || (self.settings.required != Some(true)
                && self.settings.without_exam_version.is_some()
                && self.settings.without_exam_version == self.settings.version)
    }
    fn sessions_ready(&self, c: &Course) -> Result<bool, ReadError> {
        let Some(schedule) = self.settings.confirmed_schedule.as_deref() else {
            return Ok(false);
        };
        let Some(staff) = self.settings.confirmed_staffing.as_deref() else {
            return Ok(false);
        };
        let mut coverage = crate::invoice_repository::staffing::Coverage::default();
        for (id, slot) in &c.slots {
            coverage.session(id, (slot.start, slot.end), &slot.raw_start, &slot.raw_end)?;
        }
        for ((job, time), links) in &self.links {
            for session in links {
                coverage.position(job, *time, session.as_deref());
            }
        }
        for booking in &c.bookings {
            coverage.assignment(&booking.job, (booking.start, booking.end), &booking.teacher);
        }
        Ok(coverage
            .receipt()?
            .is_some_and(|r| r.matches(Some(schedule), Some(staff))))
    }
    fn preparation(&self, c: &Course, details: &Value) -> Result<(bool, bool, bool), ReadError> {
        let zone = TimeZone::get(&self.settings.time_zone).map_err(|_| ReadError::Invalid)?;
        let mut days = BTreeMap::<(&str, String), BTreeMap<&str, String>>::new();
        let mut entries = 0;
        for b in &c.bookings {
            let (mut day, last) =
                crate::invoice_repository::period::teaching_dates(&zone, b.start, b.end)?;
            let label = format!("{}:{}:{}", b.id, epoch(b.start), epoch(b.end));
            while day <= last {
                entries += 1;
                if entries > super::MAX_PAYMENTS {
                    return Err(ReadError::TooLarge);
                }
                days.entry((&b.teacher, day.to_string()))
                    .or_default()
                    .insert(&b.id, label.clone());
                if day == last {
                    break;
                }
                day = day.tomorrow().map_err(|_| ReadError::Invalid)?;
            }
        }
        let mut teachers = BTreeMap::<&str, Vec<String>>::new();
        let mut prepared = true;
        for ((teacher, day), items) in days {
            let key = fingerprint(&items.into_values().collect::<Vec<_>>().join(","));
            prepared &= self.prepared.get(&(teacher.into(), day.clone())) == Some(&key);
            teachers
                .entry(teacher)
                .or_default()
                .push(format!("{day}:{key}"));
        }
        let source = delivery::canonical(details);
        let mut outlines = true;
        let mut access = details["ready"] == true;
        for (teacher, days) in teachers {
            outlines &= self.outlines.contains(teacher);
            if access {
                let expected = fingerprint(&format!("{source}:{}", days.join(",")));
                access = self.access.get(teacher) == Some(&expected);
            }
        }
        Ok((outlines, prepared, access))
    }
    pub(super) fn deadline(&self) -> Result<Option<Timestamp>, ReadError> {
        self.settings
            .preparation_deadline
            .as_deref()
            .map(stamp)
            .transpose()
    }
    pub(super) fn evaluate(&self, c: &Course, now: Timestamp) -> Result<Vec<Check>, ReadError> {
        let details = delivery::snapshot(&self.settings, c, &self.overrides)?;
        let assigned = !c.bookings.is_empty();
        let company = c.company.is_some();
        let (outline, instructions, access) = if assigned {
            self.preparation(c, &details)?
        } else {
            (false, false, false)
        };
        let outline_required = assigned
            && ((!c.slots.is_empty() && c.end > now)
                || c.bookings
                    .iter()
                    .any(|b| self.outlines.contains(&b.teacher)));
        Ok(vec![
            Check::new(
                "exam",
                true,
                self.exam_ready(),
                if assigned { "lecturer" } else { "management" },
            ),
            Check::new("teaching_outline", outline_required, outline, "lecturer"),
            Check::new(
                "delivery",
                true,
                details["ready"] == true,
                if company { "company" } else { "management" },
            ),
            Check::new("instructions", assigned, instructions, "lecturer"),
            Check::new("sessions", true, self.sessions_ready(c)?, "management"),
            Check::new("contact", company, self.contact.ready(), "company"),
            Check::new("access", assigned, access, "lecturer"),
        ])
    }
    pub(super) fn issues(
        &self,
        c: &Course,
        now: Timestamp,
    ) -> Result<BTreeMap<&'static str, String>, ReadError> {
        let mut issues = BTreeMap::new();
        let mut missing = vec![];
        for check in self.evaluate(c, now)?.into_iter().filter(Check::pending) {
            if check.blocking() {
                issues.insert(check.code, check.code.into());
            } else {
                missing.push(check.code);
            }
        }
        if !missing.is_empty() {
            missing.sort_unstable();
            issues.insert("preparation", missing.join(","));
        }
        Ok(issues)
    }
}
#[derive(serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TrainingReadinessCheck"))]
pub(crate) struct Check {
    pub code: &'static str,
    pub applicable: bool,
    pub complete: bool,
    pub responsible: &'static str,
}
impl Check {
    fn new(
        code: &'static str,
        applicable: bool,
        complete: bool,
        responsible: &'static str,
    ) -> Self {
        Self {
            code,
            applicable,
            complete,
            responsible,
        }
    }
    pub(super) fn pending(&self) -> bool {
        self.applicable && !self.complete
    }
    pub(super) fn blocking(&self) -> bool {
        self.code == "delivery"
    }
}
pub(super) fn from_bundle(
    bundle: Bundle,
    exams: Vec<PgRow>,
) -> Result<HashMap<String, Checks>, ReadError> {
    let mut data = HashMap::with_capacity(bundle.settings.len());
    for settings in bundle.settings {
        data.insert(
            settings.run_id.clone(),
            Checks {
                settings,
                contact: Contact::default(),
                prepared: HashMap::new(),
                access: HashMap::new(),
                overrides: BTreeMap::new(),
                outlines: HashSet::new(),
                links: HashMap::new(),
                paper: false,
            },
        );
    }
    let mut papers = crate::invoice_repository::exam_papers::Papers::default();
    for row in exams {
        if papers.observe(&row).is_err() {
            continue;
        }
    }
    for run in papers.ready_runs() {
        if let Some(checks) = data.get_mut(&run) {
            checks.paper = true;
        }
    }
    for row in &bundle.contacts {
        if let Some(checks) = data.get_mut(&row.run_id) {
            checks.contact.add(row);
        }
    }
    for (run_id, id, config) in bundle.overrides {
        if let Some(checks) = data.get_mut(&run_id) {
            checks.overrides.insert(id, config);
        }
    }
    for (run_id, lecturer, day, key) in bundle.prepared {
        if let Some(checks) = data.get_mut(&run_id) {
            checks.prepared.insert((lecturer, day), key);
        }
    }
    for (run_id, lecturer, key) in bundle.access {
        if let Some(checks) = data.get_mut(&run_id) {
            checks.access.insert(lecturer, key);
        }
    }
    for (run_id, lecturer) in bundle.outlines {
        if let Some(checks) = data.get_mut(&run_id) {
            checks.outlines.insert(lecturer);
        }
    }
    let mut corrupt_runs = HashSet::<String>::new();
    for (run_id, job, start, end, session) in bundle.staff_slots {
        if corrupt_runs.contains(&run_id) {
            continue;
        }
        let Some(checks) = data.get_mut(&run_id) else {
            continue;
        };
        let (Ok(start_ts), Ok(end_ts)) = (stamp(&start), stamp(&end)) else {
            corrupt_runs.insert(run_id);
            continue;
        };
        checks
            .links
            .entry((job, (start_ts, end_ts)))
            .or_default()
            .insert(session);
    }
    for run_id in corrupt_runs {
        data.remove(&run_id);
    }
    Ok(data)
}
pub(super) async fn load(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<HashMap<String, Checks>, ReadError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let bundle = dao::load_bundle(db, ids).await?;
    let exams = dao::load_exams(db, ids).await?;
    from_bundle(bundle, exams)
}
