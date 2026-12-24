mod dao;
pub(super) mod delivery {
    use super::{BTreeMap, Course, PgRow, ReadError, Row, Value, json};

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
        settings: &PgRow,
        course: &Course,
        overrides: &BTreeMap<String, String>,
    ) -> Result<Value, ReadError> {
        let value = |key: &str| settings.try_get::<Option<&str>, _>(key);
        let venue = value("venue")?;
        let company = settings
            .try_get::<Option<bool>, _>("company_platform")?
            .unwrap_or_default();
        let link = value("url")?.unwrap_or_default();
        let custom = value("meeting_url")?.unwrap_or_default();
        let mode: &str = settings.try_get("delivery_type")?;
        let mut sessions = vec![];
        let ready = if let Some(raw) = value("defaults")? {
            let defaults = parse(raw)?;
            let enabled = settings.try_get::<bool, _>("overrides_enabled")?;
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
        Ok(
            json!({"zone":settings.try_get::<&str,_>("time_zone")?,"mode":mode,"venue":venue,
 "readiness_link":custom,"meeting_link":link,"company_platform":company,"ready":ready,"sessions":sessions}),
        )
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
    BTreeMap, HashMap, HashSet, PgConnection, PgRow, ReadError, Row, TimeZone, Timestamp, Value,
    json,
    operations::Course,
    receipts::{epoch, fingerprint},
    stamp,
};
use dao::Input;
#[derive(Default)]
struct Contact {
    own: Option<bool>,
    default: Option<bool>,
    reachable: usize,
}
impl Contact {
    fn add(&mut self, row: &PgRow) -> Result<(), ReadError> {
        let field = |key: &str| row.try_get::<Option<&str>, _>(key);
        let id = field("id")?;
        let usable = crate::invoice_repository::links::reachable(
            field("name")?.unwrap_or_default(),
            field("email")?.unwrap_or_default(),
            field("phone")?.unwrap_or_default(),
        );
        if id == field("own_id")? {
            self.own = Some(usable);
        }
        if field("configured")?.is_some() {
            self.default.get_or_insert(false);
            if id == field("default_id")? {
                self.default = Some(usable);
            }
        }
        self.reachable += usize::from(usable);
        Ok(())
    }
    fn ready(&self) -> bool {
        self.own.or(self.default).unwrap_or(self.reachable == 1)
    }
}
type SlotKey = (Timestamp, Timestamp);
type SlotLinks = HashMap<(String, SlotKey), HashSet<Option<String>>>;
pub(super) struct Checks {
    settings: PgRow,
    contact: Contact,
    prepared: HashMap<(String, String), String>,
    access: HashMap<String, String>,
    overrides: BTreeMap<String, String>,
    outlines: HashSet<String>,
    links: SlotLinks,
    paper: bool,
}
impl Checks {
    fn sessions_ready(&self, c: &Course) -> Result<bool, ReadError> {
        let Some(schedule) = self
            .settings
            .try_get::<Option<&str>, _>("confirmed_schedule")?
        else {
            return Ok(false);
        };
        let Some(staff) = self
            .settings
            .try_get::<Option<&str>, _>("confirmed_staffing")?
        else {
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
        let zone =
            TimeZone::get(self.settings.try_get("time_zone")?).map_err(|_| ReadError::Invalid)?;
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
            .try_get::<Option<&str>, _>("preparation_deadline")?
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
                super::super::readiness::ExamDecision::read(&self.settings, self.paper)?.ready(),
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
fn target<'a>(
    all: &'a mut HashMap<String, Checks>,
    row: &PgRow,
) -> Result<&'a mut Checks, ReadError> {
    all.get_mut(row.try_get::<&str, _>("run_id")?)
        .ok_or(ReadError::Invalid)
}
pub(super) async fn load(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<HashMap<String, Checks>, ReadError> {
    let mut data = HashMap::new();
    for settings in Input::Settings.load(db, ids).await? {
        data.insert(
            settings.try_get::<String, _>("run_id")?,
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
    for row in Input::Exams.load(db, ids).await? {
        papers.observe(&row)?;
    }
    for run in papers.ready_runs() {
        if let Some(checks) = data.get_mut(&run) {
            checks.paper = true;
        }
    }
    for r in Input::Contacts.load(db, ids).await? {
        target(&mut data, &r)?.contact.add(&r)?;
    }
    for r in Input::Overrides.load(db, ids).await? {
        target(&mut data, &r)?
            .overrides
            .insert(r.try_get(1)?, r.try_get(2)?);
    }
    for r in Input::Prepared.load(db, ids).await? {
        target(&mut data, &r)?
            .prepared
            .insert((r.try_get(1)?, r.try_get(2)?), r.try_get(3)?);
    }
    for r in Input::AccessChecks.load(db, ids).await? {
        target(&mut data, &r)?
            .access
            .insert(r.try_get(1)?, r.try_get(2)?);
    }
    for r in Input::Outlines.load(db, ids).await? {
        target(&mut data, &r)?.outlines.insert(r.try_get(1)?);
    }
    for r in Input::StaffSlots.load(db, ids).await? {
        target(&mut data, &r)?
            .links
            .entry((
                r.try_get(1)?,
                (stamp(r.try_get(2)?)?, stamp(r.try_get(3)?)?),
            ))
            .or_default()
            .insert(r.try_get(4)?);
    }
    Ok(data)
}
