pub(super) mod delivery;
use super::{
    BTreeMap, BTreeSet, HashMap, HashSet, PgConnection, PgRow, ReadError, Row, TimeZone, Timestamp,
    Value, json,
    operations::Course,
    receipts::{epoch, fingerprint},
    selected, stamp,
};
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
}
impl Checks {
    fn exam_ready(&self) -> Result<bool, ReadError> {
        let r = &self.settings;
        let required = r.try_get::<Option<bool>, _>("required")?;
        let decision = r.try_get::<Option<i32>, _>("without_exam_version")?;
        Ok(r.try_get::<bool, _>("written")?
            || (required.unwrap_or(true)
                && (r.try_get::<bool, _>("timed")? || r.try_get::<bool, _>("paper")?))
            || (required != Some(true)
                && decision.is_some()
                && decision == r.try_get("version")?))
    }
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
        let mut by_time = HashMap::<SlotKey, HashMap<Option<&str>, Vec<&str>>>::new();
        for booking in &c.bookings {
            let time = (booking.start, booking.end);
            if let Some(keys) = self.links.get(&(booking.job.clone(), time)) {
                let assignments = by_time.entry(time).or_default();
                for key in keys {
                    assignments
                        .entry(key.as_deref())
                        .or_default()
                        .push(&booking.teacher);
                }
            }
        }
        let mut times = vec![];
        let mut people = vec![];
        for (id, slot) in &c.slots {
            times.push(format!("{id}:{}:{}", slot.raw_start, slot.raw_end));
            let time = (slot.start, slot.end);
            let mut assigned = BTreeSet::new();
            if let Some(assignments) = by_time.get(&time) {
                for session in [None, Some(id.as_str())] {
                    if let Some(teachers) = assignments.get(&session) {
                        assigned.extend(teachers.iter().copied());
                    }
                }
            }
            if assigned.is_empty() {
                return Ok(false);
            }
            people.push(format!(
                "{id}:{{{}}}",
                assigned.into_iter().collect::<Vec<_>>().join(",")
            ));
        }
        Ok(!times.is_empty()
            && fingerprint(&times.join("|")) == schedule
            && fingerprint(&people.join("|")) == staff)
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
                self.exam_ready()?,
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
pub(super) struct Check {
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
    for settings in selected(db, READ_SETTINGS, ids).await? {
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
            },
        );
    }
    for r in selected(db, READ_CONTACTS, ids).await? {
        target(&mut data, &r)?.contact.add(&r)?;
    }
    for r in selected(db, READ_OVERRIDES, ids).await? {
        target(&mut data, &r)?
            .overrides
            .insert(r.try_get(1)?, r.try_get(2)?);
    }
    for r in selected(db, READ_PREPARED, ids).await? {
        target(&mut data, &r)?
            .prepared
            .insert((r.try_get(1)?, r.try_get(2)?), r.try_get(3)?);
    }
    for r in selected(db, READ_ACCESS_CHECKS, ids).await? {
        target(&mut data, &r)?
            .access
            .insert(r.try_get(1)?, r.try_get(2)?);
    }
    for r in selected(db, READ_OUTLINES, ids).await? {
        target(&mut data, &r)?.outlines.insert(r.try_get(1)?);
    }
    for r in selected(db, READ_STAFF_SLOTS, ids).await? {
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

const READ_SETTINGS:&str="select run_id::text,time_zone,venue,delivery_type,preparation_deadline::text,meeting_url,confirmed_schedule,confirmed_staffing,
 company_platform,url,defaults::text,overrides_enabled,required,without_exam_version,version,written,timed,paper
 from private.training_settings where run_id=any($1::text[]::uuid[]) limit $2";
const READ_CONTACTS: &str = "select run_id::text,id::text,name,email,phone,own_id::text,configured::text,default_id::text from private.training_contacts where run_id=any($1::text[]::uuid[]) limit $2";
const READ_OVERRIDES: &str = "select run_id::text,id::text,config::text from private.training_overrides where run_id=any($1::text[]::uuid[]) limit $2";
const READ_PREPARED: &str = "select run_id::text,lecturer_id::text,teaching_day::text,schedule_key from private.training_prepared where run_id=any($1::text[]::uuid[]) limit $2";
const READ_ACCESS_CHECKS: &str = "select run_id::text,lecturer_id::text,access_key from private.training_access_checks where run_id=any($1::text[]::uuid[]) limit $2";
const READ_OUTLINES: &str = "select run_id::text,lecturer_id::text from private.training_outlines where run_id=any($1::text[]::uuid[]) limit $2";
const READ_STAFF_SLOTS: &str = "select run_id::text,job_id::text,starts_at::text,ends_at::text,course_session_id::text from private.training_staff_slots where run_id=any($1::text[]::uuid[]) limit $2";
