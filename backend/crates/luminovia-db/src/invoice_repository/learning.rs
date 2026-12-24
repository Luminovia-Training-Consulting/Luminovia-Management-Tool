//! LMS cohorts. Keep the roster and its per-user assessment facts inside a
//! single authenticated snapshot. Only aggregate values leave this service.
pub(super) mod assessment;
mod report {
    use super::{
        BTreeMap, Date, HashMap, PAGE, Period, ReadError, TimeZone, Timestamp, Value, elapsed,
        json, utc,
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
        pub(super) fn add_slot(
            &mut self,
            start: Timestamp,
            end: Timestamp,
        ) -> Result<(), ReadError> {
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
            self.metrics.hundredths =
                self.micros / 600000 + i64::from(self.micros % 600000 >= 300000);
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
            let totals = total.attach(
                json!({"courses":ids.len(),"upcoming":upcoming,"participants":participants}),
            );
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
}
mod wire_read_dao;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError,
    analytics::Scope,
    parse_uuid_bytes,
    period::{bounded, date, elapsed, stamp, utc},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use report::{Course, Metrics};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, HashMap, HashSet};
use wire_read_dao::WireReadDao;
const PAGE: usize = 25;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "LearningAnalyticsReportInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Filters {
    p_scope: Scope,
    p_organisation_id: Option<String>,
    p_from: String,
    p_until: String,
    p_status: String,
    p_search: String,
    p_page: usize,
}
struct Period {
    scope: Scope,
    org: Option<String>,
    from: Date,
    until: Date,
    status: String,
    search: String,
    offset: usize,
}
pub struct LearningRequest(Option<Period>);
impl LearningRequest {
    pub fn parse(body: &[u8], access: bool) -> Option<Self> {
        if access {
            return super::no_arguments(body).map(|_| Self(None));
        }
        let f: Filters = super::arguments(body)?;
        let from = date(&f.p_from)?;
        let until = date(&f.p_until)?;
        if until <= from
            || from.duration_until(until).as_secs() > 731 * 86400
            || !(1..=100000).contains(&f.p_page)
            || f.p_search.chars().count() > 120
            || !matches!(
                f.p_status.as_str(),
                "all" | "draft" | "upcoming" | "running" | "finished" | "archived"
            )
        {
            return None;
        }
        let org = f.p_organisation_id.map(|x| x.to_ascii_lowercase());
        if let Some(id) = &org {
            parse_uuid_bytes(id).ok()?;
        }
        Some(Self(Some(Period {
            scope: f.p_scope,
            org,
            from,
            until,
            status: f.p_status,
            search: f.p_search.trim_matches(' ').to_lowercase(),
            offset: (f.p_page - 1) * PAGE,
        })))
    }
}
// The indexed date range is only a candidate filter. A course can span
// multiple periods. Course::cohort uses all its sessions in the actor's zone.
mod runs_dao;
impl InvoiceRepository {
    pub async fn learning(
        &self,
        session: InvoiceSession,
        request: LearningRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let path = if request.0.is_none() {
            "/rpc/learning_analytics_access"
        } else {
            "/rpc/learning_analytics_report"
        };
        let mut tx = self.scoped(&session, false, path).await?;
        let actor: Option<(String, bool, bool)> =
            crate::invoice_repository::projection_dao::learning_actor()
                .record_optional(&mut tx)
                .await?;
        let Some((name, personal, staff)) = actor else {
            if request.0.is_some() {
                return Err(ReadError::Denied);
            }
            return Ok(
                br#"{"personal":false,"staff":false,"time_zone":null,"organisations":[]}"#.to_vec(),
            );
        };
        let result = if let Some(period) = request.0 {
            match period.scope {
                Scope::Personal if !personal || period.org.is_some() => {
                    return Err(ReadError::Denied);
                }
                Scope::Staff if !staff => return Err(ReadError::Denied),
                Scope::Company => {
                    let permitted: Option<bool> =
                        crate::invoice_repository::projection_dao::learning_clients_for_id(
                            period.org.as_deref().ok_or(ReadError::Denied)?,
                        )
                        .scalar_optional(&mut tx)
                        .await?;
                    if permitted != Some(true) {
                        return Err(ReadError::Denied);
                    }
                }
                _ => {}
            }
            period.load(&mut tx, &name).await?
        } else {
            let clients = WireReadDao(&mut tx).clients().await?;
            let organisations: Vec<_> = clients
                .into_iter()
                .map(|(id, name, company)| json!({"id":id,"name":name,"company":company}))
                .collect();
            json!({"personal":personal,"staff":staff,"time_zone":name,"organisations":organisations})
        };
        tx.commit().await?;
        serde_json::to_vec(&result).map_err(|_| ReadError::Invalid)
    }
}
impl Period {
    async fn load(&self, db: &mut PgConnection, name: &str) -> Result<Value, ReadError> {
        let zone = TimeZone::get(name).map_err(|_| ReadError::Invalid)?;
        let now = Timestamp::now();
        let rows = bounded(
            runs_dao::runs(
                db,
                self.scope,
                self.org.as_deref(),
                super::period::midnight(self.from, &zone)?.to_string(),
                super::period::midnight(self.until, &zone)?.to_string(),
            )
            .await?,
        )?;
        let mut courses = HashMap::new();
        for row in rows {
            let visible = self.scope != Scope::Personal || row.try_get("customer_visible")?;
            let title: String = row.try_get("title")?;
            let class: Option<String> = if visible {
                row.try_get("class_name")?
            } else {
                None
            };
            if !self.search.is_empty()
                && !title.to_lowercase().contains(&self.search)
                && !class
                    .as_ref()
                    .is_some_and(|s| s.to_lowercase().contains(&self.search))
            {
                continue;
            }
            let id: String = row.try_get("id")?;
            let course = Course {
                id: id.clone(),
                title,
                class,
                organisation: if visible {
                    row.try_get("organisation")?
                } else {
                    String::new()
                },
                archived: row.try_get("archived")?,
                published: row.try_get("published")?,
                created: stamp(row.try_get("created_at")?)?,
                start: None,
                end: None,
                metrics: Metrics::default(),
                micros: 0,
            };
            if courses.insert(id, course).is_some() {
                return Err(ReadError::Invalid);
            }
        }
        let mut ids: Vec<_> = courses.keys().cloned().collect();
        if !ids.is_empty() {
            WireReadDao(db)
                .slots(&ids, |row| {
                    let id: &str = row.try_get("course_run_id")?;
                    courses.get_mut(id).ok_or(ReadError::Invalid)?.add_slot(
                        stamp(row.try_get("starts_at")?)?,
                        stamp(row.try_get("ends_at")?)?,
                    )
                })
                .await?;
        }
        let cohorts: HashMap<_, _> = courses
            .iter()
            .map(|(id, course)| (id.clone(), course.cohort(&zone)))
            .collect();
        ids.retain(|id| {
            let c = &courses[id];
            let day = cohorts[id];
            day >= self.from
                && day < self.until
                && (self.status == "all" || self.status == c.status(now))
        });
        ids.sort_unstable_by(|a, b| cohorts[b].cmp(&cohorts[a]).then_with(|| b.cmp(a)));
        let mut people = HashSet::new();
        if !ids.is_empty() {
            let roster = WireReadDao(db).roster(&ids).await?;
            for (id, user, state) in roster {
                people.insert(user);
                let m = &mut courses.get_mut(&id).ok_or(ReadError::Invalid)?.metrics;
                m.enrolments += 1;
                m.completions += usize::from(state == "completed");
            }
            let certificates = WireReadDao(db).certificates(&ids).await?;
            for id in certificates {
                courses
                    .get_mut(&id)
                    .ok_or(ReadError::Invalid)?
                    .metrics
                    .certificates += 1;
            }
            let marks = WireReadDao(db).marks(&ids, now.to_string()).await?;
            for (id, mark, state) in marks {
                let m = &mut courses.get_mut(&id).ok_or(ReadError::Invalid)?.metrics;
                match mark.as_deref().unwrap_or(&state) {
                    "present" | "attended" => m.present += 1,
                    "absent" => m.absent += 1,
                    "excused" => m.excused += 1,
                    _ => {}
                }
            }
        }
        let page = ids.get(self.offset..).unwrap_or_default();
        let page = &page[..page.len().min(PAGE)];
        let mut result = self.render(name, now, people.len(), &ids, &courses, &cohorts)?;
        if self.scope != Scope::Company {
            result["assessment"] = assessment::load(db, page).await?;
        }
        Ok(result)
    }
}
