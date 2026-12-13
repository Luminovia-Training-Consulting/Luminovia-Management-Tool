//! Operational queues. Apply the 200-row display cap after counting occupancy,
//! deduplicating scheduled jobs and assembling complete feedback cohorts.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError,
    period::{bounded, date, midnight},
    records::instant,
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, HashMap};
const DISPLAY: usize = 200;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    p_from: String,
    p_until: String,
}
pub enum ControlRequest {
    Exceptions,
    Queues(Date, Date),
}
impl ControlRequest {
    pub fn parse(body: &[u8], exceptions: bool) -> Option<Self> {
        if exceptions {
            return super::no_arguments(body).map(|_| Self::Exceptions);
        }
        let args: Args = super::arguments(body)?;
        let from = date(&args.p_from)?;
        let until = date(&args.p_until)?;
        (until > from && from.duration_until(until).as_secs() <= 93 * 86400)
            .then_some(Self::Queues(from, until))
    }
}
struct Window {
    start: String,
    end: String,
}
impl Window {
    async fn rows(
        &self,
        db: &mut PgConnection,
        query: &'static str,
    ) -> Result<Vec<PgRow>, ReadError> {
        bounded(
            sqlx::query(query)
                .bind(&self.start)
                .bind(&self.end)
                .bind(LIMIT)
                .fetch_all(db)
                .await?,
        )
    }
    async fn jobs(&self, db: &mut PgConnection) -> Result<Vec<Value>, ReadError> {
        let jobs=self.rows(db,"select id::text,title,customer_name,starts_at::text,capacity::bigint from private.control_jobs j
 where starts_at>=$1::text::timestamptz and starts_at<$2::text::timestamptz order by j.starts_at,j.id limit $3").await?;
        let ids = jobs
            .iter()
            .map(|r| r.try_get::<String, _>(0))
            .collect::<Result<Vec<_>, _>>()?;
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let taken:Vec<String>=bounded(sqlx::query_scalar("select job_id::text from private.control_taken where job_id=any($1::text[]::uuid[]) limit $2").bind(ids).bind(LIMIT).fetch_all(db).await?)?;
        let mut counts = HashMap::<String, i64>::new();
        for id in taken {
            *counts.entry(id).or_default() += 1;
        }
        let mut result = vec![];
        for row in jobs {
            let id = text(&row, 0)?;
            let free = row.try_get::<i64, _>(4)? - counts.get(id).copied().unwrap_or_default();
            if free > 0 {
                result.push(json!({"id":id,"title":text(&row,1)?,"customer_name":text(&row,2)?,"starts_at":instant(text(&row,3)?)?,"open_positions":free}));
            }
            if result.len() == DISPLAY {
                break;
            }
        }
        Ok(result)
    }
    async fn courses(&self, db: &mut PgConnection) -> Result<(Vec<Value>, Vec<Value>), ReadError> {
        let mut preparation = BTreeMap::<String, (usize, usize, usize)>::new();
        for row in self.rows(db,"select run_id::text,done,client_visible from private.control_preparation p
 where exists(select from private.control_slots s where s.course_run_id=p.run_id and s.starts_at>=$1::text::timestamptz and s.starts_at<$2::text::timestamptz) limit $3").await?{
 let entry=preparation.entry(row.try_get(0)?).or_default();
 entry.0+=1;entry.1+=usize::from(row.try_get::<bool,_>(1)?);entry.2+=usize::from(row.try_get::<bool,_>(2)?);
 }
        let mut quality = BTreeMap::<String, (i64, i64)>::new();
        for row in self.rows(db,"select run_id::text,rating::bigint from private.control_feedback f
 where exists(select from private.control_slots s where s.course_run_id=f.run_id and s.starts_at>=$1::text::timestamptz and s.starts_at<$2::text::timestamptz) limit $3").await?{
 let entry=quality.entry(row.try_get(0)?).or_default();
 entry.0+=1;entry.1+=row.try_get::<i64,_>(1)?;
 }
        Ok((preparation.into_iter().take(DISPLAY).map(|(id,(total,complete,visible))|json!({"run_id":id,"total":total,"complete":complete,"customer_visible":visible})).collect(),
 quality.into_iter().take(DISPLAY).map(|(id,(count,sum))|{
 let average=(count>=3).then(||((sum*100+count/2)/count) as f64/100.);
 json!({"run_id":id,"responses":count,"average_rating":average})}).collect()))
    }
}
fn text(row: &PgRow, key: usize) -> Result<&str, ReadError> {
    Ok(row.try_get(key)?)
}
impl InvoiceRepository {
    pub async fn control(
        &self,
        session: InvoiceSession,
        request: ControlRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let exceptions = matches!(request, ControlRequest::Exceptions);
        let path = if exceptions {
            "/rpc/finance_pending_invoice_exceptions"
        } else {
            "/rpc/control_center"
        };
        let mut tx = self.scoped(&session, exceptions, path).await?;
        let actor:Option<(String,bool,bool,bool,bool,bool)>=sqlx::query_as("select time_zone,jobs,courses,contracts,qualifications,exceptions from private.control_actor").fetch_optional(&mut *tx).await?;
        let (name, jobs, courses, contracts, qualifications, finance) =
            actor.ok_or(ReadError::Denied)?;
        let value = match request {
            ControlRequest::Exceptions if finance => {
                let rows:Vec<(String,String,String)>=bounded(sqlx::query_as("select request_id::text,title,display_name from private.control_exceptions order by approved_at,id limit $1").bind(LIMIT).fetch_all(&mut *tx).await?)?;
                Value::Array(rows.into_iter().map(|(id,title,name)|json!({"request_id":id,"title":title,"lecturer_name":name})).collect())
            }
            ControlRequest::Queues(from, until) if jobs => {
                let zone = TimeZone::get(&name).map_err(|_| ReadError::Invalid)?;
                let window = Window {
                    start: midnight(from, &zone)?.to_string(),
                    end: midnight(until, &zone)?.to_string(),
                };
                let unstaffed = window.jobs(&mut tx).await?;
                let material = window
                    .rows(
                        &mut tx,
                        "select distinct id::text,title from private.control_material
 where starts_at>=$1::text::timestamptz and starts_at<$2::text::timestamptz order by 1 limit $3",
                    )
                    .await?;
                let mut missing = vec![];
                for r in material.iter().take(DISPLAY) {
                    missing.push(json!({"id":text(r,0)?,"title":text(r,1)?}));
                }
                let mut cancellations = vec![];
                for r in sqlx::query("select id::text,job_id::text,title,lecturer_id::text,event_type::text,created_at::text from private.control_cancellations c
 where created_at>=$1::text::timestamptz and created_at<$2::text::timestamptz order by c.created_at desc,c.id limit 200").bind(&window.start).bind(&window.end).fetch_all(&mut *tx).await?{
 cancellations.push(json!({"id":text(&r,0)?,"job_id":text(&r,1)?,"title":text(&r,2)?,"lecturer_id":text(&r,3)?,"event_type":text(&r,4)?,"created_at":instant(text(&r,5)?)?}));
 }
                let mut tasks = vec![];
                for r in sqlx::query("select id::text,title,due_at::text,state::text,assignee_id::text from private.control_tasks t
 where due_at>=$1::text::timestamptz and due_at<$2::text::timestamptz and due_at<$3::text::timestamptz order by t.due_at,t.id limit 200").bind(&window.start).bind(&window.end).bind(Timestamp::now().to_string()).fetch_all(&mut *tx).await?{
 tasks.push(json!({"id":text(&r,0)?,"title":text(&r,1)?,"due_at":instant(text(&r,2)?)?,"state":text(&r,3)?,"assignee_id":text(&r,4)?}));
 }
                let mut requests = vec![];
                for r in sqlx::query("select id::text,organisation_id::text,name,title,status::text,job_id::text,created_at::text from private.control_requests r
 where created_at>=$1::text::timestamptz and created_at<$2::text::timestamptz order by r.created_at desc,r.id limit 200").bind(&window.start).bind(&window.end).fetch_all(&mut *tx).await?{
 requests.push(json!({"id":text(&r,0)?,"organisation_id":text(&r,1)?,"organisation_name":text(&r,2)?,"title":text(&r,3)?,"status":text(&r,4)?,"job_id":r.try_get::<Option<&str>,_>(5)?,"created_at":instant(text(&r,6)?)?}));
 }
                let mut expiring = vec![];
                if contracts {
                    for r in sqlx::query("select id::text,user_id::text,expires_at::text from private.control_contracts c where expires_at>=$1::text::timestamptz and expires_at<$2::text::timestamptz order by c.expires_at,c.id limit 200").bind(&window.start).bind(&window.end).fetch_all(&mut *tx).await?{
 expiring.push(json!({"id":text(&r,0)?,"user_id":text(&r,1)?,"expires_at":instant(text(&r,2)?)?}));
 }
                }
                let mut topics = vec![];
                if qualifications {
                    for r in sqlx::query("select user_id::text,topic_id::text,label_de,label_en,valid_until::text from private.control_qualifications q where valid_until>=$1::text::timestamptz and valid_until<$2::text::timestamptz order by q.valid_until,q.user_id,q.topic_id limit 200").bind(&window.start).bind(&window.end).fetch_all(&mut *tx).await?{
 topics.push(json!({"user_id":text(&r,0)?,"topic_id":text(&r,1)?,"label_de":text(&r,2)?,"label_en":text(&r,3)?,"valid_until":instant(text(&r,4)?)?}));
 }
                }
                let (preparation, quality) = if courses {
                    window.courses(&mut tx).await?
                } else {
                    (vec![], vec![])
                };
                json!({"from":from.to_string(),"until":until.to_string(),"time_zone":name,"unstaffed":unstaffed,"missing_documents":missing,"cancellations":cancellations,"overdue_tasks":tasks,"requests":requests,"contracts_expiring":expiring,"qualifications_expiring":topics,"preparation":preparation,"quality":quality})
            }
            _ => return Err(ReadError::Denied),
        };
        tx.commit().await?;
        serde_json::to_vec(&value).map_err(|_| ReadError::Invalid)
    }
}
