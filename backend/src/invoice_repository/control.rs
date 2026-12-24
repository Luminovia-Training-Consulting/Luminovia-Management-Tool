//! Operational queues. Apply the 200-row display cap after counting occupancy,
//! deduplicating scheduled jobs and assembling complete feedback cohorts.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError,
    period::{bounded, date, midnight},
    records::instant,
    vacancies,
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::BTreeMap;
mod wire_read_dao;
pub(super) use wire_read_dao::job_signature;
const DISPLAY: usize = 200;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ControlCenterInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Args {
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
    async fn missing_material(&self, db: &mut PgConnection) -> Result<Vec<Value>, ReadError> {
        let mut missing = Vec::with_capacity(DISPLAY);
        for row in wire_read_dao::missing_material(db, &self.start, &self.end).await? {
            missing.push(json!({"id":text(&row,0)?,"title":text(&row,1)?}));
        }
        Ok(missing)
    }

    async fn jobs(&self, db: &mut PgConnection) -> Result<Vec<Value>, ReadError> {
        let from = self
            .start
            .parse::<Timestamp>()
            .map_err(|_| ReadError::Invalid)?;
        let until = self
            .end
            .parse::<Timestamp>()
            .map_err(|_| ReadError::Invalid)?;
        let jobs = vacancies::available(
            db,
            wire_read_dao::jobs(&self.start, &self.end),
            vacancies::Scope::Control,
            from,
            until,
        )
        .await?;
        // Rank only jobs with remaining capacity. Canonical UUIDs break ties.
        let mut ranked = BTreeMap::new();
        for offer in jobs {
            let id =
                super::parse_uuid_bytes(text(&offer.row, 0)?).map_err(|_| ReadError::Invalid)?;
            ranked.insert((offer.start, id), offer);
            if ranked.len() > DISPLAY {
                ranked.pop_last();
            }
        }
        ranked
            .into_values()
            .map(|offer| {
                let row = &offer.row;
                Ok(json!({
                    "id": text(row,0)?,
                    "title": text(row,1)?,
                    "customer_name": text(row,2)?,
                    "starts_at": super::period::utc(offer.start),
                    "open_positions": offer.free,
                }))
            })
            .collect()
    }

    async fn courses(&self, db: &mut PgConnection) -> Result<(Vec<Value>, Vec<Value>), ReadError> {
        let mut preparation = Vec::new();
        let mut quality = Vec::new();
        for row in wire_read_dao::courses(db, &self.start, &self.end).await? {
            let run_id = text(&row, 0)?;
            let count = row.try_get::<i64, _>(1)?;
            if let Some(sum) = row.try_get::<Option<i64>, _>(4)? {
                let average = (count >= 3).then(|| {
                    ((i128::from(sum) * 100 + i128::from(count / 2)) / i128::from(count)) as f64
                        / 100.
                });
                quality.push(json!({"run_id":run_id,"responses":count,"average_rating":average}));
            } else {
                let complete = row.try_get::<Option<i64>, _>(2)?.unwrap_or_default();
                let visible = row.try_get::<Option<i64>, _>(3)?.unwrap_or_default();
                preparation.push(json!({"run_id":run_id,"total":count,"complete":complete,"customer_visible":visible}));
            }
        }
        Ok((preparation, quality))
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
        let actor: Option<(String, bool, bool, bool, bool, bool)> =
            crate::invoice_repository::projection_dao::control_actor()
                .record_optional(&mut tx)
                .await?;
        let (name, jobs, courses, contracts, qualifications, finance) =
            actor.ok_or(ReadError::Denied)?;
        let value = match request {
            ControlRequest::Exceptions if finance => {
                let rows: Vec<(String, String, String)> = bounded(
                    crate::invoice_repository::projection_dao::control_exceptions_bounded()
                        .record_all(&mut tx)
                        .await?,
                )?;
                Value::Array(rows.into_iter().map(|(id,title,name)|json!({"request_id":id,"title":title,"lecturer_name":name})).collect())
            }
            ControlRequest::Queues(from, until)
                if jobs || courses || contracts || qualifications =>
            {
                let zone = TimeZone::get(&name).map_err(|_| ReadError::Invalid)?;
                let window = Window {
                    start: midnight(from, &zone)?.to_string(),
                    end: midnight(until, &zone)?.to_string(),
                };
                let (unstaffed, missing, cancellations, tasks, requests) = if jobs {
                    let unstaffed = window.jobs(&mut tx).await?;
                    let missing = window.missing_material(&mut tx).await?;
                    let mut cancellations = vec![];
                    for r in
                        wire_read_dao::cancellations(&mut tx, &window.start, &window.end).await?
                    {
                        cancellations.push(json!({"id":text(&r,0)?,"job_id":text(&r,1)?,"title":text(&r,2)?,"lecturer_id":text(&r,3)?,"event_type":text(&r,4)?,"created_at":instant(text(&r,5)?)?}));
                    }
                    let mut tasks = vec![];
                    for r in wire_read_dao::tasks(
                        &mut tx,
                        &window.start,
                        &window.end,
                        Timestamp::now().to_string(),
                    )
                    .await?
                    {
                        tasks.push(json!({"id":text(&r,0)?,"title":text(&r,1)?,"due_at":instant(text(&r,2)?)?,"state":text(&r,3)?,"assignee_id":text(&r,4)?}));
                    }
                    let mut requests = vec![];
                    for r in wire_read_dao::requests(&mut tx, &window.start, &window.end).await? {
                        requests.push(json!({"id":text(&r,0)?,"organisation_id":text(&r,1)?,"organisation_name":text(&r,2)?,"title":text(&r,3)?,"status":text(&r,4)?,"job_id":r.try_get::<Option<&str>,_>(5)?,"created_at":instant(text(&r,6)?)?}));
                    }
                    (unstaffed, missing, cancellations, tasks, requests)
                } else {
                    (vec![], vec![], vec![], vec![], vec![])
                };
                let mut expiring = vec![];
                if contracts {
                    for r in wire_read_dao::contracts(&mut tx, &window.start, &window.end).await? {
                        expiring.push(json!({"id":text(&r,0)?,"user_id":text(&r,1)?,"expires_at":instant(text(&r,2)?)?}));
                    }
                }
                let mut topics = vec![];
                if qualifications {
                    for r in
                        wire_read_dao::qualifications(&mut tx, &window.start, &window.end).await?
                    {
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
