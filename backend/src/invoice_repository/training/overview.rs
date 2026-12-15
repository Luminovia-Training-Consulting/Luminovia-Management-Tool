//! Reuse the same checklist for cards, overview and dashboard. Only the
//! minimum DTO for the requested surface crosses the HTTP boundary.
use super::{
    Deserialize, HashMap, HashSet, InvoiceRepository, InvoiceSession, PgConnection, PgRow,
    ReadError, Row, Timestamp, Value, json,
    operations::{Course, schedules},
    parse_uuid_bytes,
    readiness::{self, Check, Checks},
    utc,
};
use crate::invoice_repository::arguments;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cards {
    p_course_run_ids: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Next {
    p_job_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Overview {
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
    async fn rows(&self, db: &mut PgConnection, now: Timestamp) -> Result<Vec<PgRow>, ReadError> {
        let cutoff = Timestamp::from_microsecond(now.as_microsecond() - 30 * 86400 * 1000000)
            .map_err(|_| ReadError::Invalid)?;
        let rows=match self{
 Self::Cards(ids)=>sqlx::query("select id::text,title,organisation_id::text from private.readiness_runs where id=any($1::text[]::uuid[])").bind(ids).fetch_all(db).await?,
 Self::Next(job)=>sqlx::query("select id::text,title,organisation_id::text from private.readiness_runs r
 where exists(select from private.readiness_next_jobs j where j.run_id=r.id and j.job_id=$1::text::uuid and j.ends_at>$2::text::timestamptz)
 and (not exists(select from private.training_slots s where s.run_id=r.id)
 or exists(select from private.training_slots s where s.run_id=r.id and s.ends_at>=$3::text::timestamptz)) limit 1")
 .bind(job).bind(now.to_string()).bind(cutoff.to_string()).fetch_all(db).await?,
 Self::Overview(past)=>overview_rows(db,if *past {cutoff} else {now}).await?
 };
        Ok(rows)
    }
}
// Keep only the best 250 rows. Unscheduled courses come first and
// the course UUID breaks equal-start ties. Fetch metadata after ranking.
async fn overview_rows(db: &mut PgConnection, cutoff: Timestamp) -> Result<Vec<PgRow>, ReadError> {
    const PAGE: usize = 250;
    let mut selected = std::collections::BTreeSet::new();
    let mut rows=sqlx::query("select r.id::text,s.starts_at::text
        from private.readiness_runs r left join private.training_slots s on s.run_id=r.id
        where not exists(select from private.training_slots x where x.run_id=r.id)
        or exists(select from private.training_slots x where x.run_id=r.id and x.ends_at>=$1::text::timestamptz)
        order by r.id").bind(utc(cutoff)).fetch(&mut *db);
    let mut current: Option<(Option<Timestamp>, String)> = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let key: &str = row.try_get("id")?;
        let start = row
            .try_get::<Option<&str>, _>("starts_at")?
            .map(crate::invoice_repository::period::stamp)
            .transpose()?;
        if let Some((first, id)) = &mut current
            && id.as_str() == key
        {
            if let Some(at) = start {
                *first = Some(first.map_or(at, |old| old.min(at)));
            }
            continue;
        }
        if let Some(entry) = current.replace((start, key.to_owned())) {
            selected.insert(entry);
            if selected.len() > PAGE {
                selected.pop_last();
            }
        }
    }
    drop(rows);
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
    Ok(sqlx::query(
        "select r.id::text,r.title,r.organisation_id::text,r.organisation_name,r.time_zone
        from unnest($1::text[]::uuid[]) with ordinality picked(id,pos)
        join private.readiness_runs r on r.id=picked.id order by picked.pos",
    )
    .bind(ids)
    .fetch_all(db)
    .await?)
}

fn progress(c: &Course, checks: &[Check]) -> Value {
    let applicable = checks.iter().filter(|x| x.applicable).count();
    let done = applicable - checks.iter().filter(|x| x.pending()).count();
    json!({"id":c.id,"title":c.title,"percentage":(done*100+applicable/2)/applicable.max(1),"applicable_count":applicable,"completed_count":done})
}
fn overview(
    c: &Course,
    settings: &Checks,
    row: &PgRow,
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
    result["organisation_name"] = json!(row.try_get::<Option<&str>, _>("organisation_name")?);
    result["time_zone"] = json!(row.try_get::<&str, _>("time_zone")?);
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
        let rows = request.0.rows(&mut tx, now).await?;
        let mut courses = HashMap::new();
        let mut ids = Vec::with_capacity(rows.len());
        for r in &rows {
            let id: String = r.try_get(0)?;
            ids.push(id.clone());
            courses.insert(
                id.clone(),
                Course::empty(id, r.try_get(1)?, r.try_get(2)?, now),
            );
        }
        schedules(&mut tx, &ids, &mut courses).await?;
        let settings = readiness::load(&mut tx, &ids).await?;
        tx.commit().await?;
        let mut output = vec![];
        for (r, id) in rows.iter().zip(&ids) {
            let course = &courses[id];
            let checks = settings.get(id).ok_or(ReadError::Invalid)?;
            match &request.0 {
                Request::Overview(_) => output.push(overview(
                    course,
                    checks,
                    r,
                    now,
                    &session.actor.to_string(),
                )?),
                Request::Cards(_) => output.push(progress(course, &checks.evaluate(course, now)?)),
                Request::Next(_) => {
                    let items = checks.evaluate(course, now)?;
                    let step = items
                        .iter()
                        .filter(|v| v.pending())
                        .min_by_key(|v| !v.blocking())
                        .map(|v| json!({"code":v.code,"responsible":v.responsible}));
                    output.push(json!({"id":id,"step":step}));
                }
            }
        }
        let result = match request.0 {
            Request::Next(_) => output.pop().unwrap_or(Value::Null),
            Request::Cards(order) => {
                let mut by_id: HashMap<_, _> = ids.into_iter().zip(output).collect();
                Value::Array(
                    order
                        .into_iter()
                        .filter_map(|id| by_id.remove(&id))
                        .collect(),
                )
            }
            Request::Overview(_) => Value::Array(output),
        };
        serde_json::to_vec(&result).map_err(|_| ReadError::Invalid)
    }
}
