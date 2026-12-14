//! Training control center. One permission snapshot for the queues, capacity
//! and customer ledger. Filters never broaden a caller's permission scope.
mod capacity;
pub(super) mod delivery_plan;
pub(super) mod delivery_view;
mod operations;
pub(super) mod venues;
pub use delivery_view::DeliveryRequest;
mod overview;
pub use overview::PreparationRequest;
mod readiness;
pub(super) mod receipts;

use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, parse_uuid_bytes,
    period::{bounded, date, midnight, stamp, utc},
    records::cents,
    settlement::{Balance, load_balances},
};
use crate::dashboard::money;
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    p_from: String,
    p_until: String,
    p_organisation_id: Option<String>,
    p_topic_id: Option<String>,
}
pub struct TrainingRequest {
    from: Date,
    until: Date,
    company: Option<String>,
    topic: Option<String>,
}
impl TrainingRequest {
    pub fn parse(body: &[u8]) -> Option<Self> {
        let a: Args = super::arguments(body)?;
        let from = date(&a.p_from)?;
        let until = date(&a.p_until)?;
        if until <= from || from.duration_until(until).as_secs() > 93 * 86400 {
            return None;
        }
        for id in [&a.p_organisation_id, &a.p_topic_id].into_iter().flatten() {
            parse_uuid_bytes(id).ok()?;
        }
        Some(Self {
            from,
            until,
            company: a.p_organisation_id.map(|x| x.to_ascii_lowercase()),
            topic: a.p_topic_id.map(|x| x.to_ascii_lowercase()),
        })
    }
}
struct Context {
    range: TrainingRequest,
    zone: TimeZone,
    begin: Timestamp,
    end: Timestamp,
    now: Timestamp,
}
type Companies = BTreeSet<(String, String)>;
type Topics = BTreeSet<(String, String, String)>;

pub(super) async fn issues(
    db: &mut PgConnection,
    range: TrainingRequest,
) -> Result<Value, ReadError> {
    let name: String =
        sqlx::query_scalar("select time_zone from private.training_actor where courses")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(ReadError::Denied)?;
    let ctx = Context::new(range, &name)?;
    operations::read(db, &ctx, &mut Companies::new(), &mut Topics::new()).await
}
impl Context {
    fn new(range: TrainingRequest, name: &str) -> Result<Self, ReadError> {
        let zone = TimeZone::get(name).map_err(|_| ReadError::Invalid)?;
        Ok(Context {
            begin: midnight(range.from, &zone)?,
            end: midnight(range.until, &zone)?,
            zone,
            range,
            now: Timestamp::now(),
        })
    }

    async fn window(
        &self,
        db: &mut PgConnection,
        q: &'static str,
    ) -> Result<Vec<PgRow>, ReadError> {
        bounded(
            sqlx::query(q)
                .bind(self.begin.to_string())
                .bind(self.end.to_string())
                .bind(LIMIT)
                .fetch_all(db)
                .await?,
        )
    }
}
async fn selected(
    db: &mut PgConnection,
    q: &'static str,
    ids: &[String],
) -> Result<Vec<PgRow>, ReadError> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    bounded(sqlx::query(q).bind(ids).bind(LIMIT).fetch_all(db).await?)
}
fn number(n: i128) -> Result<serde_json::Number, ReadError> {
    money(n.try_into().map_err(|_| ReadError::Invalid)?).map_err(|_| ReadError::Invalid)
}
async fn receivables(
    db: &mut PgConnection,
    ctx: &Context,
    clients: &mut Companies,
) -> Result<Value, ReadError> {
    let rows=bounded(sqlx::query("select id::text,number,total_amount::text,currency,due_on::text,organisation_id::text,name
 from private.training_receivables where issued_on>=$1::text::date and issued_on<$2::text::date order by due_on,id limit $3")
 .bind(ctx.range.from.to_string()).bind(ctx.range.until.to_string()).bind(LIMIT).fetch_all(&mut *db).await?)?;
    let mut balances = HashMap::new();
    for r in &rows {
        let org: String = r.try_get("organisation_id")?;
        clients.insert((r.try_get("name")?, org.clone()));
        if ctx.range.company.as_ref().is_some_and(|id| *id != org) {
            continue;
        }
        let mut b = Balance::default();
        b.original = i128::from(cents(r.try_get("total_amount")?)?);
        balances.insert(r.try_get::<String, _>("id")?, b);
    }
    load_balances(db, &mut balances).await?;
    let today = ctx.zone.to_datetime(ctx.now).date().to_string();
    let mut totals = BTreeMap::<String, [i128; 3]>::new();
    let mut overdue = vec![];
    for r in rows {
        let id: &str = r.try_get("id")?;
        let Some(b) = balances.get(id) else { continue };
        let currency: &str = r.try_get("currency")?;
        let t = totals.entry(currency.into()).or_default();
        t[0] += b.net();
        t[1] += b.retained();
        t[2] += b.outstanding();
        if overdue.len() < 100
            && b.outstanding() > 0
            && let Some(day) = r.try_get::<Option<&str>, _>("due_on")?
            && day < today.as_str()
        {
            overdue.push(json!({"id":id,"number":r.try_get::<&str,_>("number")?,"organisation":r.try_get::<&str,_>("name")?,"currency":currency,
 "due_on":day,"outstanding_total":number(b.outstanding())?}));
        }
    }
    let mut currencies = vec![];
    for (code, [invoice, paid, due]) in totals {
        currencies.push(json!({"currency":code,"invoiced":number(invoice)?,"received":number(paid)?,"outstanding":number(due)?}));
    }
    Ok(json!({"currencies":currencies,"overdue":overdue}))
}
impl InvoiceRepository {
    pub async fn training(
        &self,
        session: InvoiceSession,
        range: TrainingRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(&session, false, "/rpc/training_control_center")
            .await?;
        let (name, gross, courses, capacity): (String, bool, bool, bool) =
            sqlx::query_as("select time_zone,gross,courses,capacity from private.training_actor")
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(ReadError::Denied)?;
        let ctx = Context::new(range, &name)?;
        let mut clients = Companies::new();
        let mut topics = Topics::new();
        let receivables = if gross {
            receivables(&mut tx, &ctx, &mut clients).await?
        } else {
            Value::Null
        };
        let capacity = if capacity {
            capacity::read(&mut tx, &ctx).await?
        } else {
            Value::Null
        };
        let operations = if courses {
            operations::read(&mut tx, &ctx, &mut clients, &mut topics).await?
        } else {
            Value::Null
        };
        tx.commit().await?;
        let organisations: Vec<_> = clients
            .into_iter()
            .map(|(name, id)| json!({"id":id,"name":name}))
            .collect();
        let topics: Vec<_> = topics
            .into_iter()
            .map(|(de, id, en)| json!({"id":id,"label_de":de,"label_en":en}))
            .collect();
        serde_json::to_vec(&json!({"time_zone":name,"operations":operations,"capacity":capacity,"receivables":receivables,
 "filters":{"organisations":organisations,"topics":topics}})).map_err(|_|ReadError::Invalid)
    }
}
