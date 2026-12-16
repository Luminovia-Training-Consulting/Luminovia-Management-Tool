//! Fee and cash dates are independent. Session durations use elapsed time.
use super::super::period::{elapsed, minutes, utc};
use super::{Bills, Cursor, Date, ReadError, Snapshot, Timestamp, midnight, stamp};
use crate::invoice_repository::records::cents;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::{BTreeMap, HashMap};
type Money = i128;
fn decimal(value: Money) -> String {
    format!(
        "{}{}.{:02}",
        if value < 0 { "-" } else { "" },
        value.abs() / 100,
        value.abs() % 100
    )
}
fn amount(value: &str) -> Result<Money, ReadError> {
    cents(value).map(Money::from)
}
#[derive(Default)]
struct MoneyRow {
    fee: Option<Money>,
    gross: Option<Money>,
    platform: Option<Money>,
    missing: usize,
    issued: Option<Money>,
    outstanding: Option<Money>,
    paid: Option<Money>,
    invoices: usize,
}
fn add(target: &mut Option<Money>, value: Money) {
    *target.get_or_insert(0) += value;
}
fn total(v: Option<Money>) -> String {
    v.map(decimal).unwrap_or_else(|| "0".into())
}
impl MoneyRow {
    fn render(&self, currency: &str, gross: bool, details: bool) -> Value {
        let mut value = json!({
            "currency": currency,
            "confirmed_fee": total(self.fee),
            "gross": gross.then(||self.gross.map(decimal)),
            "platform": gross.then(||self.platform.map(decimal)),
            "missing_gross": gross.then_some(self.missing)
        });
        if !details {
            value["invoiced"] = json!(total(self.issued));
            value["outstanding"] = json!(total(self.outstanding.filter(|amount| *amount != 0)));
            value["paid"] = json!(total(self.paid));
            value["invoice_count"] = json!(self.invoices);
        }
        value
    }
}
#[derive(Default)]
struct Bucket {
    assignments: usize,
    sessions: usize,
    micros: i64,
    money: BTreeMap<String, MoneyRow>,
}
impl Bucket {
    fn render(&self, gross: bool) -> Value {
        json!({"assignments":self.assignments,"sessions":self.sessions,"teaching_minutes":minutes(self.micros),"currencies":self.currencies(gross,false)})
    }
    fn currencies(&self, gross: bool, details: bool) -> Vec<Value> {
        self.money
            .iter()
            .map(|(key, m)| m.render(key, gross, details))
            .collect()
    }
    fn row(&mut self, currency: &str) -> &mut MoneyRow {
        self.money.entry(currency.to_owned()).or_default()
    }
}
struct Period {
    months: BTreeMap<Date, Bucket>,
    total: Bucket,
}
impl Period {
    fn both(&mut self, day: Date) -> Result<[&mut Bucket; 2], ReadError> {
        Ok([
            &mut self.total,
            self.months
                .get_mut(&day.first_of_month())
                .ok_or(ReadError::Invalid)?,
        ])
    }
    fn teaching(
        &mut self,
        s: &Snapshot,
        start: Timestamp,
        end: Timestamp,
    ) -> Result<(), ReadError> {
        let mut at = start.max(s.begin);
        let until = end.min(s.end);
        while at < until {
            let day = s.zone.to_datetime(at).date();
            let next = day
                .last_of_month()
                .tomorrow()
                .map_err(|_| ReadError::Invalid)?;
            let stop = until.min(midnight(next, &s.zone)?);
            if stop <= at {
                return Err(ReadError::Invalid);
            }
            for b in self.both(day)? {
                b.micros += elapsed(at, stop);
                b.sessions += usize::from(start == at);
            }
            at = stop;
        }
        Ok(())
    }
    fn bills(&mut self, s: &Snapshot, bills: &Bills) -> Result<(), ReadError> {
        let mut paid = HashMap::<&str, Money>::new();
        for (id, at, currency, value) in &bills.payments {
            let cash = amount(value)?;
            *paid.entry(id).or_default() += cash;
            let at = stamp(at)?;
            if at >= s.begin && at < s.end {
                for b in self.both(s.zone.to_datetime(at).date())? {
                    add(&mut b.row(currency).paid, cash);
                }
            }
        }
        for (id, day, currency, value) in &bills.invoices {
            let due = amount(value)?;
            let outstanding = (due - paid.get(id.as_str()).copied().unwrap_or_default()).max(0);
            for b in self.both(super::date(day).ok_or(ReadError::Invalid)?)? {
                let m = b.row(currency);
                m.invoices += 1;
                add(&mut m.issued, due);
                add(&mut m.outstanding, outstanding);
            }
        }
        for (day, currency, value) in &bills.repayments {
            let date = super::date(day).ok_or(ReadError::Invalid)?;
            if midnight(date, &s.zone)? <= s.now {
                for b in self.both(date)? {
                    add(&mut b.row(currency).paid, -amount(value)?);
                }
            }
        }
        Ok(())
    }
}
struct Overlap {
    last: Timestamp,
    first: Timestamp,
    micros: i64,
    count: usize,
}
const PAGE: usize = 60;
pub(super) struct Schedule {
    spans: Vec<(Timestamp, Timestamp)>,
    overlaps: HashMap<String, Overlap>,
    page: BTreeMap<Cursor, Option<Value>>,
    more: bool,
}
impl Schedule {
    pub(super) fn extend_end(&mut self, claim: &str, stop: Timestamp) -> Result<(), ReadError> {
        let span = self.overlaps.get_mut(claim).ok_or(ReadError::Invalid)?;
        span.last = span.last.max(stop);
        Ok(())
    }

    pub fn ids(&self) -> Vec<String> {
        self.overlaps.keys().cloned().collect()
    }

    // Only the first assignment page needs amounts for the entire summary.
    // On later pages fetch details for at most 60 distinct claims.
    pub fn select(
        rows: Vec<(String, String, String)>,
        begin: Timestamp,
        end: Timestamp,
        details: bool,
        after: Option<Cursor>,
    ) -> Result<Self, ReadError> {
        let mut spans = Vec::new();
        let mut overlaps = HashMap::new();
        for (claim, start, stop) in rows {
            let (start, stop) = (stamp(&start)?, stamp(&stop)?);
            if !details {
                spans.push((start, stop));
            }
            let at = start.max(begin);
            let entry = overlaps.entry(claim).or_insert(Overlap {
                first: at,
                last: stop,
                micros: 0,
                count: 0,
            });
            entry.first = entry.first.min(at);
            entry.last = entry.last.max(stop);
            entry.count += 1;
            entry.micros += elapsed(at, stop.min(end));
        }
        let mut page = BTreeMap::new();
        let mut more = false;
        if details {
            for (id, o) in &overlaps {
                let key = (o.first, id.clone());
                if after.as_ref().is_some_and(|cursor| key <= *cursor) {
                    continue;
                }
                page.insert(key, None);
                if page.len() > PAGE {
                    page.pop_last();
                    more = true;
                }
            }
            if after.is_some() {
                overlaps.retain(|id, o| page.contains_key(&(o.first, id.clone())));
            }
        }
        Ok(Self {
            spans,
            overlaps,
            page,
            more,
        })
    }
}
pub(super) fn render(mut s: Snapshot) -> Result<Vec<u8>, ReadError> {
    let mut period = Period {
        months: BTreeMap::new(),
        total: Bucket::default(),
    };
    let mut day = s.from.first_of_month();
    while day <= s.through {
        period.months.insert(day, Bucket::default());
        day = day
            .last_of_month()
            .tomorrow()
            .map_err(|_| ReadError::Invalid)?;
    }
    for &(start, end) in &s.schedule.spans {
        period.teaching(&s, start, end)?;
    }
    let mut states = [0usize; 3];
    for row in &s.claims {
        let id: &str = row.try_get("claim_id")?;
        let job: &str = row.try_get("job_id")?;
        let currency: &str = row.try_get("currency")?;
        let internal: bool = row.try_get("company_internal")?;
        let anchor = s.anchors.owns(job, id);
        let start = *s.starts.get(id).ok_or(ReadError::Invalid)?;
        let in_period = start >= s.begin && start < s.end;
        if !s.assignments && !in_period {
            continue;
        }
        let read = |key: &str| row.try_get::<Option<&str>, _>(key);
        let fee = if internal {
            amount(read("internal_fee")?.unwrap_or("0"))?
        } else {
            amount(read("revised_total")?.unwrap_or(row.try_get("total_amount")?))?
        };
        let ledger = !s.assignments || read("ledger_currency")? == Some(currency);
        let mut gross = None;
        let mut platform = None;
        if s.gross {
            if ledger {
                gross = read("gross_total_amount")?.map(amount).transpose()?;
                if s.assignments {
                    platform = read("revised_platform")?
                        .or(read("platform_total_amount")?)
                        .map(amount)
                        .transpose()?;
                }
            }
            if internal && gross.is_none() {
                gross = super::internal_revenue(anchor, read("internal_amount")?)
                    .map(amount)
                    .transpose()?;
            }
            if !s.assignments || (internal && platform.is_none()) {
                platform = gross.map(|v| v - fee);
            }
        }
        let buckets = if s.assignments {
            vec![&mut period.total]
        } else {
            period.both(s.zone.to_datetime(start).date())?.into()
        };
        for b in buckets {
            b.assignments += 1;
            let m = b.row(currency);
            add(&mut m.fee, fee);
            if let Some(value) = gross {
                add(&mut m.gross, value);
            }
            if let Some(value) = platform {
                add(&mut m.platform, value);
            }
            if gross.is_none() && (!internal || (!s.assignments && anchor == Some(true))) {
                m.missing += 1;
            }
        }
        if !s.assignments {
            continue;
        }
        let o = s.schedule.overlaps.get(id).ok_or(ReadError::Invalid)?;
        let end = o.last;
        let state = if end <= s.now {
            0
        } else if start > s.now {
            1
        } else {
            2
        };
        states[state] += 1;
        let key = (o.first, id.to_owned());
        let Some(item) = s.schedule.page.get_mut(&key) else {
            continue;
        };
        *item = Some(json!({
            "claim_id": id,
            "job_id": row.try_get::<bool,_>("visible")?.then_some(job),
            "title": row.try_get::<&str,_>("title")?,
            "starts_at": utc(start),
            "ends_at": utc(end),
            "state": (["completed","upcoming","in_progress"][state]),
            "sessions": o.count,
            "teaching_minutes": minutes(o.micros),
            "currency": currency,
            "confirmed_fee": decimal(fee),
            "gross": gross.map(decimal),
            "platform": platform.map(decimal),
            "company_internal": internal,
            "fee_in_period": in_period
        }));
    }
    let output = if s.assignments {
        let cursor = s
            .schedule
            .page
            .last_key_value()
            .filter(|_| s.schedule.more)
            .map(|((at, id), _)| json!({"at":utc(*at),"claim_id":id}));
        let page = s
            .schedule
            .page
            .into_values()
            .collect::<Option<Vec<_>>>()
            .ok_or(ReadError::Invalid)?;
        let summary = s.cursor.is_none().then(|| {
            json!({
                "assignments": period.total.assignments,
                "completed": states[0],
                "upcoming": states[1],
                "in_progress": states[2],
                "currencies": period.total.currencies(s.gross,true)
            })
        });
        json!({"items":page,"can_gross":s.gross,"summary":summary,"next_cursor":cursor})
    } else {
        period.bills(&s, &s.bills)?;
        let months: Vec<_> = period
            .months
            .iter()
            .map(|(date, b)| {
                let mut v = b.render(s.gross);
                v["month"] = json!(date.to_string());
                v
            })
            .collect();
        json!({
            "lecturer": {"id": s.lecturer,"display_name": s.name},
            "time_zone": s.zone_name,
            "can_gross": s.gross,
            "months": months,
            "totals": period.total.render(s.gross)
        })
    };
    serde_json::to_vec(&output).map_err(|_| ReadError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_fields_and_negative_cash() {
        let m = MoneyRow {
            fee: Some(0),
            paid: Some(-7),
            platform: Some(550000),
            gross: Some(550000),
            ..Default::default()
        };
        let private = m.render("EUR", false, false);
        assert_eq!(private["paid"], "-0.07");
        assert_eq!(private["confirmed_fee"], "0.00");
        for key in ["gross", "platform", "missing_gross"] {
            assert!(private[key].is_null());
        }
        assert_eq!(m.render("EUR", true, true)["platform"], "5500.00");
    }
    #[test]
    fn overlap_key_is_clipped_and_duplicate_sessions_do_not_duplicate_assignments() {
        let begin = "2027-01-01T00:00:00Z".parse().unwrap();
        let end = "2027-02-01T00:00:00Z".parse().unwrap();
        let rows = vec![
            (
                "a".into(),
                "2026-12-31 23:00:00+00".into(),
                "2027-01-01 01:00:00+00".into(),
            ),
            (
                "a".into(),
                "2027-01-04 14:00:00+00".into(),
                "2027-01-04 15:00:00+00".into(),
            ),
        ];
        let schedule = Schedule::select(rows, begin, end, true, None).unwrap();
        assert_eq!(schedule.page.len(), 1);
        assert_eq!(schedule.overlaps["a"].first, begin);
        assert_eq!(minutes(schedule.overlaps["a"].micros), 120.);
    }
}
