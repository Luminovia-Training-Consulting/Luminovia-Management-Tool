//! LMS cohorts. Keep the roster and its per-user assessment facts inside a
//! single authenticated snapshot. Only aggregate values leave this service.
pub(super) mod assessment;
mod report;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError,
    analytics::Scope,
    parse_uuid_bytes,
    period::{bounded, bounded_rows, date, elapsed, stamp, utc},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use report::{Course, Metrics};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, HashMap, HashSet};
const PAGE: usize = 25;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Filters {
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
const RUNS:&str="select id::text,title,organisation,class_name,customer_visible,published,archived_at is not null as archived,created_at::text
 from private.learning_runs_v2 r where ($1::text::uuid is null or organisation_id=$1::text::uuid)
 and (r.id in (select course_run_id from private.learning_slots
                where starts_at >= $6::text::timestamptz and starts_at < $7::text::timestamptz)
      or (created_at >= $6::text::timestamptz and created_at < $7::text::timestamptz
          and not exists(select from private.learning_slots s where s.course_run_id=r.id)))
 and (($2 and staff) or (archived_at is null and (($3 and teacher) or ($4 and company)))) limit $5";
const SLOTS: &str = "select course_run_id::text,starts_at::text,ends_at::text from private.learning_slots where course_run_id=any($1::text[]::uuid[]) limit $2";
const ROSTER: &str = "select course_run_id::text,user_id::text,status::text from private.learning_roster where course_run_id=any($1::text[]::uuid[]) limit $2";
const MARKS: &str = "select course_run_id::text,register_status::text,state::text from private.learning_marks where course_run_id=any($1::text[]::uuid[]) and ends_at<=$3::text::timestamptz limit $2";
const CERTS: &str = "select run_id::text from private.learning_certificates where run_id=any($1::text[]::uuid[]) limit $2";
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
            sqlx::query_as("select time_zone,personal,staff from private.learning_actor")
                .fetch_optional(&mut *tx)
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
                    let permitted: Option<bool> = sqlx::query_scalar(
                        "select company from private.learning_clients where id=$1::text::uuid",
                    )
                    .bind(period.org.as_deref().ok_or(ReadError::Denied)?)
                    .fetch_optional(&mut *tx)
                    .await?;
                    if permitted != Some(true) {
                        return Err(ReadError::Denied);
                    }
                }
                _ => {}
            }
            period.load(&mut tx, &name).await?
        } else {
            let clients:Vec<(String,String,bool)>=bounded(sqlx::query_as("select id::text,name,company from private.learning_clients order by name,id limit $1")
 .bind(MAX_PAYMENTS as i64+1).fetch_all(&mut *tx).await?)?;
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
type Triple = (String, String, String);
type Mark = (String, Option<String>, String);
impl Period {
    async fn load(&self, db: &mut PgConnection, name: &str) -> Result<Value, ReadError> {
        let zone = TimeZone::get(name).map_err(|_| ReadError::Invalid)?;
        let now = Timestamp::now();
        let limit = MAX_PAYMENTS as i64 + 1;
        let rows = bounded(
            sqlx::query(RUNS)
                .bind(&self.org)
                .bind(self.scope == Scope::Staff)
                .bind(self.scope == Scope::Personal)
                .bind(self.scope == Scope::Company)
                .bind(limit)
                .bind(super::period::midnight(self.from, &zone)?.to_string())
                .bind(super::period::midnight(self.until, &zone)?.to_string())
                .fetch_all(&mut *db)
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
            bounded_rows(db, sqlx::query(SLOTS).bind(&ids), |row| {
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
            let roster: Vec<Triple> = bounded(
                sqlx::query_as(ROSTER)
                    .bind(&ids)
                    .bind(limit)
                    .fetch_all(&mut *db)
                    .await?,
            )?;
            for (id, user, state) in roster {
                people.insert(user);
                let m = &mut courses.get_mut(&id).ok_or(ReadError::Invalid)?.metrics;
                m.enrolments += 1;
                m.completions += usize::from(state == "completed");
            }
            let certificates: Vec<String> = bounded(
                sqlx::query_scalar(CERTS)
                    .bind(&ids)
                    .bind(limit)
                    .fetch_all(&mut *db)
                    .await?,
            )?;
            for id in certificates {
                courses
                    .get_mut(&id)
                    .ok_or(ReadError::Invalid)?
                    .metrics
                    .certificates += 1;
            }
            let marks: Vec<Mark> = bounded(
                sqlx::query_as(MARKS)
                    .bind(&ids)
                    .bind(limit)
                    .bind(now.to_string())
                    .fetch_all(&mut *db)
                    .await?,
            )?;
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
