use super::{
    BTreeMap, Date, HashMap, PAGE, Period, ReadError, TimeZone, Timestamp, Value, elapsed, json,
    utc,
};
#[derive(Default)]
pub(super) struct Metrics {
    pub enrolments: usize,
    pub completions: usize,
    pub certificates: usize,
    sessions: usize,
    hundredths: i64,
    pub present: usize,
    pub absent: usize,
    pub excused: usize,
}
impl Metrics {
    fn add(&mut self, other: &Self) -> Result<(), ReadError> {
        self.enrolments += other.enrolments;
        self.completions += other.completions;
        self.certificates += other.certificates;
        self.sessions += other.sessions;
        self.hundredths = self
            .hundredths
            .checked_add(other.hundredths)
            .ok_or(ReadError::Invalid)?;
        self.present += other.present;
        self.absent += other.absent;
        self.excused += other.excused;
        Ok(())
    }
    fn attach(&self, mut value: Value) -> Value {
        value["sessions"] = json!(self.sessions);
        value["minutes"] = json!(self.hundredths as f64 / 100.);
        value["enrolments"] = json!(self.enrolments);
        value["completions"] = json!(self.completions);
        value["certificates"] = json!(self.certificates);
        value["present"] = json!(self.present);
        value["absent"] = json!(self.absent);
        value["excused"] = json!(self.excused);
        value
    }
}
pub(super) struct Course {
    pub id: String,
    pub title: String,
    pub organisation: String,
    pub class: Option<String>,
    pub archived: bool,
    pub published: bool,
    pub created: Timestamp,
    pub start: Option<Timestamp>,
    pub end: Option<Timestamp>,
    pub metrics: Metrics,
    pub micros: i64,
}
impl Course {
    pub(super) fn add_slot(&mut self, start: Timestamp, end: Timestamp) -> Result<(), ReadError> {
        if end < start {
            return Err(ReadError::Invalid);
        }
        self.start = Some(self.start.map_or(start, |t| t.min(start)));
        self.end = Some(self.end.map_or(end, |t| t.max(end)));
        self.metrics.sessions += 1;
        self.micros = self
            .micros
            .checked_add(elapsed(start, end))
            .ok_or(ReadError::Invalid)?;
        // Round at the course boundary. Monthly totals must agree with the rows.
        self.metrics.hundredths = self.micros / 600000 + i64::from(self.micros % 600000 >= 300000);
        Ok(())
    }
    pub(super) fn cohort(&self, zone: &TimeZone) -> Date {
        zone.to_datetime(self.start.unwrap_or(self.created)).date()
    }
    pub(super) fn status(&self, now: Timestamp) -> &'static str {
        if self.archived {
            "archived"
        } else if !self.published || self.start.is_none() {
            "draft"
        } else if self.end.is_some_and(|t| t <= now) {
            "finished"
        } else if self.start.is_some_and(|t| t > now) {
            "upcoming"
        } else {
            "running"
        }
    }
}
#[derive(Default)]
struct Month {
    finished: usize,
    upcoming: usize,
    enrolments: usize,
    completions: usize,
}
impl Period {
    pub(super) fn render(
        &self,
        name: &str,
        now: Timestamp,
        participants: usize,
        ids: &[String],
        courses: &HashMap<String, Course>,
        cohorts: &HashMap<String, Date>,
    ) -> Result<Value, ReadError> {
        let mut day = self.from.first_of_month();
        let mut months = BTreeMap::new();
        while day < self.until {
            months.insert(day, Month::default());
            day = day
                .last_of_month()
                .tomorrow()
                .map_err(|_| ReadError::Invalid)?;
        }
        let mut total = Metrics::default();
        let mut upcoming = 0;
        let mut page = Vec::with_capacity(PAGE);
        for (index, id) in ids.iter().enumerate() {
            let c = &courses[id];
            let status = c.status(now);
            let cohort = *cohorts.get(id).ok_or(ReadError::Invalid)?;
            let month = months
                .get_mut(&cohort.first_of_month())
                .ok_or(ReadError::Invalid)?;
            month.finished += usize::from(status == "finished");
            month.upcoming += usize::from(status == "upcoming");
            month.enrolments += c.metrics.enrolments;
            month.completions += c.metrics.completions;
            upcoming += usize::from(status == "upcoming");
            total.add(&c.metrics)?;
            if (self.offset..self.offset + PAGE).contains(&index) {
                page.push(c.metrics.attach(json!({"id":c.id,"title":c.title,"organisation":c.organisation,"class_name":c.class,
 "status":status,"starts_at":c.start.map(utc),"ends_at":c.end.map(utc),"cohort_date":cohort.to_string()})));
            }
        }
        let totals = total
            .attach(json!({"courses":ids.len(),"upcoming":upcoming,"participants":participants}));
        let months: Vec<_> = months
            .into_iter()
            .map(|(d, m)| {
                json!({"month":d.to_string(),"finished":m.finished,
 "upcoming":m.upcoming,"enrolments":m.enrolments,"completions":m.completions})
            })
            .collect();
        Ok(json!({"time_zone":name,"totals":totals,"months":months,"courses":page}))
    }
}
