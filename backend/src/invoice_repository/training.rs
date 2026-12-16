//! Training control center. One permission snapshot for the queues, capacity
//! and customer ledger. Filters never broaden a caller's permission scope.
mod capacity;
mod dao;
use dao::TrainingDao;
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
    let actor = TrainingDao(db).actor().await?;
    if !actor.courses {
        return Err(ReadError::Denied);
    }
    let ctx = Context::new(range, &actor.zone)?;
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
    let today = ctx.zone.to_datetime(ctx.now).date().to_string();
    let mut balances = HashMap::new();
    let mut selected = Vec::new();
    TrainingDao(db)
        .invoices(ctx, |invoice| {
            clients.insert((invoice.name.to_owned(), invoice.organisation.to_owned()));
            if ctx
                .range
                .company
                .as_deref()
                .is_some_and(|id| id != invoice.organisation)
            {
                return Ok(());
            }
            let mut balance = Balance::default();
            balance.original = i128::from(cents(invoice.amount)?);
            balances.insert(invoice.id.to_owned(), balance);
            // Keep only overdue candidates in due-date order, then evaluate
            // outstanding balances after all payments have been applied.
            let candidate = invoice.due.filter(|day| *day < today.as_str()).map(|day| {
                (
                    day.to_owned(),
                    invoice.number.to_owned(),
                    invoice.name.to_owned(),
                )
            });
            selected.push((
                invoice.id.to_owned(),
                invoice.currency.to_owned(),
                candidate,
            ));
            Ok(())
        })
        .await?;
    load_balances(db, &mut balances).await?;
    let mut totals = BTreeMap::<String, [i128; 3]>::new();
    let mut overdue = vec![];
    for (id, currency, candidate) in selected {
        let Some(b) = balances.get(&id) else { continue };
        let outstanding = b.outstanding();
        if overdue.len() < 100
            && outstanding > 0
            && let Some((day, invoice_number, organisation)) = candidate
        {
            overdue.push(
                json!({"id":id,"number":invoice_number,"organisation":organisation,
                "currency":currency,"due_on":day,"outstanding_total":number(outstanding)?}),
            );
        }
        let t = totals.entry(currency).or_default();
        t[0] += b.net();
        t[1] += b.retained();
        t[2] += outstanding;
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
        let dao::Actor {
            zone: name,
            gross,
            courses,
            capacity,
        } = TrainingDao(&mut tx).actor().await?;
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
