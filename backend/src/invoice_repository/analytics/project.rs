//! Group authorized facts in integer cents and elapsed microseconds. The
//! assignment start and the overlapping classroom time are distinct events.
use super::{Context, Date, Facts, ReadError, Scope, Timestamp, date, midnight};
use crate::{
    dashboard::money,
    invoice_repository::{
        period::{elapsed, minutes, stamp},
        records::cents,
    },
};
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
struct Balance {
    net: [i128; 2],
    gross: [i128; 2],
    missing: usize,
    margin: i128,
    lecturer: i128,
    customer: i128,
}
fn number(visible: bool, n: i128) -> Result<Value, ReadError> {
    if !visible {
        return Ok(Value::Null);
    }
    money(n.try_into().map_err(|_| ReadError::Invalid)?)
        .map(Value::Number)
        .map_err(|_| ReadError::Invalid)
}
impl Balance {
    fn render(&self, ctx: &Context) -> Result<Value, ReadError> {
        Ok(json!({
        "past_net":number(ctx.net,self.net[0])?,
        "future_net":number(ctx.net,self.net[1])?,
        "past_gross":number(ctx.gross,self.gross[0])?,
        "future_gross":number(ctx.gross,self.gross[1])?,
        "missing_gross":ctx.gross.then_some(self.missing),
        "known_platform_margin":number(ctx.margin(),self.margin)?,
        "lecturer_cash":number(ctx.lecturer_cash,self.lecturer)?,
        "customer_cash":number(ctx.gross,self.customer)?
        }))
    }
}
struct Month {
    start: Timestamp,
    stop: Timestamp,
    assignments: [usize; 2],
    duration: [i64; 2],
    positions: i64,
    balances: BTreeMap<&'static str, Balance>,
}
impl Month {
    fn balance(&mut self, currency: &str) -> Result<&mut Balance, ReadError> {
        self.balances.get_mut(currency).ok_or(ReadError::Invalid)
    }
    fn render(&self, ctx: &Context, day: Date) -> Result<Value, ReadError> {
        let mut currencies = serde_json::Map::new();
        for (code, balance) in &self.balances {
            currencies.insert((*code).into(), balance.render(ctx)?);
        }
        Ok(json!({
        "month":day.to_string(),"history":self.start<ctx.now,"forecast":self.stop>ctx.now,
        "past_assignments":self.assignments[0],"future_assignments":self.assignments[1],
        "past_minutes":minutes(self.duration[0]),"future_minutes":minutes(self.duration[1]),
        "open_positions":ctx.jobs.then_some(self.positions),"currencies":currencies
        }))
    }
}
struct Calendar(BTreeMap<Date, Month>);
impl Calendar {
    fn new(ctx: &Context) -> Result<Self, ReadError> {
        let mut day = ctx.from.first_of_month();
        let mut months = BTreeMap::new();
        while day < ctx.until {
            let next = day
                .last_of_month()
                .tomorrow()
                .map_err(|_| ReadError::Invalid)?;
            let start = ctx.begin.max(midnight(day, &ctx.zone)?);
            let stop = ctx.end.min(midnight(next, &ctx.zone)?);
            months.insert(
                day,
                Month {
                    start,
                    stop,
                    assignments: [0; 2],
                    duration: [0; 2],
                    positions: 0,
                    balances: ["EUR", "AUD", "CHF", "USD"]
                        .into_iter()
                        .map(|code| (code, Balance::default()))
                        .collect(),
                },
            );
            day = next;
        }
        Ok(Self(months))
    }
    fn month(&mut self, ctx: &Context, at: Timestamp) -> Result<&mut Month, ReadError> {
        let date = ctx.zone.to_datetime(at).date().first_of_month();
        self.0.get_mut(&date).ok_or(ReadError::Invalid)
    }
    fn session(
        &mut self,
        ctx: &Context,
        from: Timestamp,
        until: Timestamp,
    ) -> Result<(), ReadError> {
        let mut at = from.max(ctx.begin);
        let end = until.min(ctx.end);
        while at < end {
            let m = self.month(ctx, at)?;
            let stop = m.stop.min(end);
            if stop <= at {
                return Err(ReadError::Invalid);
            }
            let split = ctx.now.clamp(at, stop);
            m.duration[0] += elapsed(at, split);
            m.duration[1] += elapsed(split, stop);
            at = stop;
        }
        Ok(())
    }
    fn cash(
        &mut self,
        ctx: &Context,
        at: Timestamp,
        code: &str,
        raw: &str,
        customer: bool,
        negative: bool,
    ) -> Result<(), ReadError> {
        if at > ctx.now || at < ctx.begin || at >= ctx.end {
            return Ok(());
        }
        let b = self.month(ctx, at)?.balance(code)?;
        let value = i128::from(cents(raw)?) * if negative { -1 } else { 1 };
        if customer {
            b.customer += value
        } else {
            b.lecturer += value
        }
        Ok(())
    }
}
pub(super) fn render(ctx: Context, f: Facts) -> Result<Vec<u8>, ReadError> {
    let mut cal = Calendar::new(&ctx)?;
    let mut first = HashMap::<String, Timestamp>::with_capacity(f.sessions.len());
    for (id, start, end) in f.sessions {
        let start = stamp(&start)?;
        first
            .entry(id)
            .and_modify(|at| *at = (*at).min(start))
            .or_insert(start);
        cal.session(&ctx, start, stamp(&end)?)?;
    }
    for row in f.claims {
        let id: &str = row.try_get("id")?;
        let at = first.remove(id).ok_or(ReadError::Invalid)?;
        let period = usize::from(at >= ctx.now);
        let month = cal.month(&ctx, at)?;
        month.assignments[period] += 1;
        let b = month.balance(row.try_get("currency")?)?;
        let text = |key: &str| row.try_get::<Option<&str>, _>(key);
        let fee = if ctx.net {
            let raw = text("revised_total")?
                .or(text("total_amount")?)
                .ok_or(ReadError::Invalid)?;
            let value = i128::from(cents(raw)?);
            b.net[period] += value;
            value
        } else {
            0
        };
        if ctx.gross {
            let job: &str = row.try_get("job_id")?;
            let anchor = f.anchors.get(job).map(|(_, claim)| claim.as_str());
            let mut gross = text("gross_total_amount")?;
            if ctx.margin() && gross.is_none() && row.try_get::<bool, _>("company_internal")? {
                gross = super::super::staff::internal_revenue(
                    anchor.map(|first| first == id),
                    text("internal_amount")?,
                );
            }
            if let Some(raw) = gross {
                let value = i128::from(cents(raw)?);
                b.gross[period] += value;
                if ctx.margin() {
                    b.margin += value - fee;
                }
            } else if anchor.is_none() || anchor == Some(id) {
                b.missing += 1;
            }
        }
    }
    let mut taken = HashMap::<String, i64>::with_capacity(f.occupied.len());
    for job in f.occupied {
        *taken.entry(job).or_default() += 1;
    }
    for (job, start, capacity) in f.jobs {
        let free = (capacity - taken.get(&job).copied().unwrap_or_default()).max(0);
        cal.month(&ctx, stamp(&start)?)?.positions += free;
    }
    for (at, code, amount) in f.payments {
        cal.cash(&ctx, stamp(&at)?, &code, &amount, false, false)?;
    }
    for (day, code, amount) in f.repayments {
        let at = midnight(date(&day).ok_or(ReadError::Invalid)?, &ctx.zone)?;
        cal.cash(&ctx, at, &code, &amount, false, true)?;
    }
    for (at, code, amount, reversed) in f.receipts {
        cal.cash(&ctx, stamp(&at)?, &code, &amount, true, reversed.is_some())?;
    }
    for (at, created, code, amount, reversed) in f.refunds {
        cal.cash(
            &ctx,
            stamp(&at.unwrap_or(created))?,
            &code,
            &amount,
            true,
            reversed.is_none(),
        )?;
    }
    let months = cal
        .0
        .into_iter()
        .map(|(day, m)| m.render(&ctx, day))
        .collect::<Result<Vec<_>, _>>()?;
    serde_json::to_vec(&json!({"time_zone":ctx.name,"can_model_pipeline":ctx.net&&ctx.scope==Scope::Staff,"months":months})).map_err(|_|ReadError::Invalid)
}
