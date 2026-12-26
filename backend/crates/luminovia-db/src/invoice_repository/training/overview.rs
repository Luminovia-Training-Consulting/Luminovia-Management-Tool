//! Reuse the same checklist for cards, overview and dashboard. Only the
//! minimum DTO for the requested surface crosses the HTTP boundary.
mod dao;
use super::{
    Deserialize, HashMap, HashSet, InvoiceRepository, InvoiceSession, PgConnection, ReadError,
    Timestamp, Value, json,
    operations::{Course, schedules},
    parse_uuid_bytes,
    readiness::{self, Check, Checks},
    utc,
};
use crate::invoice_repository::arguments;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseCardReadinessInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Cards {
    p_course_run_ids: Vec<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "DashboardNextCoursePreparationInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Next {
    p_job_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseReadinessOverviewInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Overview {
    p_include_past: Option<bool>,
}
enum Request {
    Cards(Vec<String>),
    Next(String),
    Overview(bool),
}
pub struct PreparationRequest(Request);
impl PreparationRequest {
    pub fn cards(body: &[u8]) -> Option<Self> {
        let Cards {
            mut p_course_run_ids,
        } = arguments(body)?;
        if p_course_run_ids.len() > 24 {
            return None;
        }
        for id in &mut p_course_run_ids {
            parse_uuid_bytes(id).ok()?;
            id.make_ascii_lowercase();
        }
        let mut seen = HashSet::new();
        p_course_run_ids.retain(|id| seen.insert(id.clone()));
        Some(Self(Request::Cards(p_course_run_ids)))
    }
    pub fn next(body: &[u8]) -> Option<Self> {
        let Next { p_job_id } = arguments(body)?;
        parse_uuid_bytes(&p_job_id).ok()?;
        Some(Self(Request::Next(p_job_id)))
    }
    pub fn overview(body: &[u8]) -> Option<Self> {
        let Overview { p_include_past } = arguments(body)?;
        Some(Self(Request::Overview(p_include_past.unwrap_or(false))))
    }
}
impl Request {
    fn path(&self) -> &'static str {
        match self {
            Self::Next(_) => "/rpc/dashboard_next_course_preparation",
            Self::Cards(_) => "/rpc/course_card_readiness",
            Self::Overview(_) => "/rpc/course_readiness_overview",
        }
    }
    async fn rows(
        &self,
        db: &mut PgConnection,
        now: Timestamp,
    ) -> Result<Vec<dao::Run>, ReadError> {
        let cutoff = Timestamp::from_microsecond(now.as_microsecond() - 30 * 86400 * 1000000)
            .map_err(|_| ReadError::Invalid)?;
        match self {
            Self::Cards(_) => Ok(Vec::new()),
            Self::Next(job) => dao::next(db, job, now, cutoff).await,
            Self::Overview(past) => overview_rows(db, if *past { cutoff } else { now }).await,
        }
    }
}
// Keep only the best 250 rows. Unscheduled courses come first and
// the course UUID breaks equal-start ties. Fetch metadata after ranking.
async fn overview_rows(
    db: &mut PgConnection,
    cutoff: Timestamp,
) -> Result<Vec<dao::Run>, ReadError> {
    const PAGE: usize = 250;
    let mut selected = std::collections::BTreeSet::new();
    let mut current: Option<(Option<Timestamp>, String)> = None;
    dao::starts(db, cutoff, |key, start| {
        if let Some((first, id)) = &mut current
            && id.as_str() == key
        {
            if let Some(at) = start {
                *first = Some(first.map_or(at, |old| old.min(at)));
            }
            return;
        }
        if let Some(entry) = current.replace((start, key.to_owned())) {
            selected.insert(entry);
            if selected.len() > PAGE {
                selected.pop_last();
            }
        }
    })
    .await?;
    if let Some(entry) = current {
        selected.insert(entry);
    }
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    let ids = selected
        .into_iter()
        .take(PAGE)
        .map(|(_, id)| id)
        .collect::<Vec<_>>();
    dao::details(db, &ids).await
}

fn progress(c: &Course, checks: &[Check]) -> Value {
    let applicable = checks.iter().filter(|x| x.applicable).count();
    let done = applicable - checks.iter().filter(|x| x.pending()).count();
    json!({"id":c.id,"title":c.title,"percentage":(done*100+applicable/2)/applicable.max(1),"applicable_count":applicable,"completed_count":done})
}
pub(crate) async fn card_progress_map(
    db: &mut PgConnection,
    ids: &[String],
    now: Timestamp,
) -> Result<HashMap<String, Value>, ReadError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut unique = Vec::with_capacity(ids.len());
    let mut seen = HashSet::with_capacity(ids.len());
    for raw in ids {
        parse_uuid_bytes(raw).map_err(|_| ReadError::BadRequest)?;
        let normalized = raw.to_ascii_lowercase();
        if seen.insert(normalized.clone()) {
            unique.push(normalized);
        }
    }
    let mut bundle = dao::cards_bundle(db, &unique).await?;
    if bundle.cards.is_empty() {
        return Ok(HashMap::new());
    }
    let mut courses = HashMap::with_capacity(bundle.cards.len());
    let mut found_ids = Vec::with_capacity(bundle.cards.len());
    for r in &mut bundle.cards {
        let id = std::mem::take(&mut r.id);
        found_ids.push(id.clone());
        courses.insert(
            id.clone(),
            Course::empty(id, std::mem::take(&mut r.title), r.company.take(), now),
        );
    }
    super::operations::apply_schedules(bundle.slots, bundle.allocations, &mut courses)?;
    let exams = readiness::dao::load_exams(db, &found_ids).await?;
    let settings = readiness::from_bundle(bundle.readiness, exams)?;
    let mut by_id = HashMap::with_capacity(found_ids.len());
    for id in found_ids {
        let Some(course) = courses.get(&id) else {
            continue;
        };
        let Some(checks) = settings.get(&id) else {
            continue;
        };
        if let Ok(evaluated) = checks.evaluate(course, now) {
            by_id.insert(id, progress(course, &evaluated));
        }
    }
    Ok(by_id)
}
fn overview(
    c: &Course,
    settings: &Checks,
    row: &dao::Run,
    now: Timestamp,
    actor: &str,
) -> Result<Value, ReadError> {
    let checks = settings.evaluate(c, now)?;
    let mut result = progress(c, &checks);
    let configured = settings.deadline()?;
    let start = (!c.slots.is_empty()).then_some(c.start);
    let end = (!c.slots.is_empty()).then_some(c.end);
    let overdue = configured.is_some_and(|t| t <= now)
        || start.is_some_and(|t| t.as_microsecond() - now.as_microsecond() <= 86400 * 1000000);
    let status = if !checks.iter().any(Check::pending) {
        if end.is_some_and(|t| t <= now) {
            "completed"
        } else {
            "ready"
        }
    } else if overdue || checks.iter().any(|v| v.blocking() && v.pending()) {
        "blocked"
    } else {
        "attention_required"
    };
    result["status"] = json!(status);
    result["checks"] = json!(checks);
    result["organisation_name"] = json!(row.name);
    result["time_zone"] = json!(row.zone.as_deref().ok_or(ReadError::Invalid)?);
    result["starts_at"] = json!(start.map(utc));
    result["ends_at"] = json!(end.map(utc));
    result["as_of"] = json!(utc(now));
    result["preparation_deadline"] = json!(configured.map(utc));
    result["is_mine"] = json!(c.bookings.iter().any(|b| b.teacher == actor));
    Ok(result)
}
impl InvoiceRepository {
    pub async fn preparation(
        &self,
        session: InvoiceSession,
        request: PreparationRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self.scoped(&session, false, request.0.path()).await?;
        let now = Timestamp::now();
        let result = if let Request::Cards(order) = request.0 {
            let mut by_id = card_progress_map(&mut tx, &order, now).await?;
            tx.commit().await?;
            Value::Array(
                order
                    .into_iter()
                    .filter_map(|id| by_id.remove(&id))
                    .collect(),
            )
        } else {
            let mut rows = request.0.rows(&mut tx, now).await?;
            let mut courses = HashMap::new();
            let mut ids = Vec::with_capacity(rows.len());
            for r in &mut rows {
                let id = std::mem::take(&mut r.id);
                ids.push(id.clone());
                courses.insert(
                    id.clone(),
                    Course::empty(id, std::mem::take(&mut r.title), r.company.take(), now),
                );
            }
            schedules(&mut tx, &ids, &mut courses).await?;
            let settings = readiness::load(&mut tx, &ids).await?;
            tx.commit().await?;
            let mut output = vec![];
            let actor_id = session.actor.to_string();
            for (r, id) in rows.iter().zip(&ids) {
                let Some(course) = courses.get(id) else {
                    continue;
                };
                let Some(checks) = settings.get(id) else {
                    continue;
                };
                match &request.0 {
                    Request::Overview(_) => {
                        if let Ok(item) = overview(course, checks, r, now, &actor_id) {
                            output.push(item);
                        }
                    }
                    Request::Cards(_) => return Err(ReadError::Invalid),
                    Request::Next(_) => {
                        if let Ok(items) = checks.evaluate(course, now) {
                            let step = items
                                .iter()
                                .filter(|v| v.pending())
                                .min_by_key(|v| !v.blocking())
                                .map(|v| json!({"code":v.code,"responsible":v.responsible}));
                            output.push(json!({"id":id,"step":step}));
                        }
                    }
                }
            }
            match request.0 {
                Request::Next(_) => output.pop().unwrap_or(Value::Null),
                Request::Cards(_) => return Err(ReadError::Invalid),
                Request::Overview(_) => Value::Array(output),
            }
        };
        serde_json::to_vec(&result).map_err(|_| ReadError::Invalid)
    }
}
