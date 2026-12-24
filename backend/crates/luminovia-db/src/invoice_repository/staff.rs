//! Internal lecturer reports. All reads use one MFA and edition-checked snapshot.
mod report {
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
}
mod wire_read_dao;
use super::revenue::{Anchors, internal_revenue};
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, parse_uuid_bytes,
    period::{bounded, date, midnight, stamp},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::json;
use sqlx::postgres::PgRow;
pub(super) use wire_read_dao::allowed;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "StaffLecturerFinanceAccountsInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_search: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "StaffLecturerFinancePeriodInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Period {
    p_lecturer_id: String,
    p_from: String,
    p_until: String,
    p_after_at: Option<String>,
    p_after_claim_id: Option<String>,
}
type Cursor = (Timestamp, String);
enum Request {
    Accounts(String),
    Details {
        lecturer: String,
        from: Date,
        through: Date,
        assignments: bool,
        cursor: Option<Cursor>,
    },
}
pub struct StaffRequest(Request);
impl StaffRequest {
    pub fn parse(body: &[u8], accounts: bool, assignments: bool) -> Option<Self> {
        if accounts {
            let body = if body.is_empty() {
                b"{}".as_slice()
            } else {
                body
            };
            let s = super::arguments::<Search>(body)?
                .p_search
                .unwrap_or_default();
            let term = s.trim_matches(' ').to_lowercase();
            return (term.chars().count() <= 100).then_some(Self(Request::Accounts(term)));
        }
        let p = super::arguments::<Period>(body)?;
        parse_uuid_bytes(&p.p_lecturer_id).ok()?;
        let from = date(&p.p_from)?;
        let through = date(&p.p_until)?;
        if through < from || from.duration_until(through).as_secs() > 730 * 86400 {
            return None;
        }
        let cursor = match (p.p_after_at, p.p_after_claim_id) {
            (None, None) => None,
            (Some(at), Some(id)) if assignments => {
                parse_uuid_bytes(&id).ok()?;
                Some((at.parse().ok()?, id.to_ascii_lowercase()))
            }
            _ => return None,
        };
        Some(Self(Request::Details {
            lecturer: p.p_lecturer_id.to_ascii_lowercase(),
            from,
            through,
            assignments,
            cursor,
        }))
    }
}
type Entry = (String, String, String, String);
#[derive(Default)]
struct Bills {
    invoices: Vec<Entry>,
    payments: Vec<Entry>,
    repayments: Vec<(String, String, String)>,
}
struct Snapshot {
    from: Date,
    through: Date,
    zone: TimeZone,
    zone_name: String,
    begin: Timestamp,
    end: Timestamp,
    now: Timestamp,
    lecturer: String,
    name: String,
    gross: bool,
    assignments: bool,
    cursor: Option<Cursor>,
    schedule: report::Schedule,
    starts: std::collections::HashMap<String, Timestamp>,
    claims: Vec<PgRow>,
    anchors: Anchors,
    bills: Bills,
}
impl InvoiceRepository {
    pub async fn staff(
        &self,
        session: InvoiceSession,
        request: StaffRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let path = match &request.0 {
            Request::Accounts(_) => "/rpc/staff_lecturer_finance_accounts",
            Request::Details {
                assignments: true, ..
            } => "/rpc/staff_lecturer_finance_assignments",
            _ => "/rpc/staff_lecturer_finance_report",
        };
        let mut tx = self.scoped(&session, true, path).await?;
        let (zone_name, gross): (String, bool) = wire_read_dao::reader(&mut tx)
            .await?
            .ok_or(ReadError::Denied)?;

        let (lecturer, from, through, assignments, cursor) = match request.0 {
            Request::Accounts(term) => {
                let names: Vec<(String, String)> = bounded(
                    crate::invoice_repository::projection_dao::staff_finance_subjects_bounded()
                        .record_all(&mut tx)
                        .await?,
                )?;
                tx.commit().await?;
                return tokio::task::spawn_blocking(move || {
                    let mut names: Vec<_> = names
                        .into_iter()
                        .map(|(id, name)| (name.to_lowercase(), name, id))
                        .filter(|(lower, _, _)| lower.contains(&term))
                        .collect();
                    names.sort_unstable();
                    let output: Vec<_> = names
                        .into_iter()
                        .take(50)
                        .map(|(_, name, id)| json!({"id":id,"display_name":name}))
                        .collect();
                    serde_json::to_vec(&output).map_err(|_| ReadError::Invalid)
                })
                .await
                .map_err(|_| ReadError::Unavailable)?;
            }
            Request::Details {
                lecturer,
                from,
                through,
                assignments,
                cursor,
            } => (lecturer, from, through, assignments, cursor),
        };
        let name =
            crate::invoice_repository::projection_dao::staff_finance_subjects_for_id(&lecturer)
                .scalar_optional(&mut tx)
                .await?
                .ok_or(ReadError::BadRequest)?;
        let zone = TimeZone::get(&zone_name).map_err(|_| ReadError::Invalid)?;
        let begin = midnight(from, &zone)?;
        let end = midnight(through.tomorrow().map_err(|_| ReadError::Invalid)?, &zone)?;
        if cursor
            .as_ref()
            .is_some_and(|(t, _)| *t < begin || *t >= end)
        {
            return Err(ReadError::BadRequest);
        }
        let now = Timestamp::now();
        let sessions = bounded(wire_read_dao::sessions(&mut tx, &lecturer, begin, end).await?)?;
        let after = cursor.clone();
        let mut schedule = tokio::task::spawn_blocking(move || {
            report::Schedule::select(sessions, begin, end, assignments, after)
        })
        .await
        .map_err(|_| ReadError::Unavailable)??;
        let ids = schedule.ids();
        // A course may have later sessions outside the report period.
        // They affect lifecycle status, never billed time or period totals.
        if assignments && !ids.is_empty() {
            wire_read_dao::extend_sessions(&mut tx, &lecturer, &ids, end, &mut schedule).await?;
        }
        use super::forecast::dao::{Sessions, starts};
        let starts = starts(&mut tx, Sessions::Claims(&ids)).await?;
        let expected = ids.len();
        let claims = if ids.is_empty() {
            vec![]
        } else {
            use wire_read_dao::{Revision, revisions};
            let versions = revisions(&mut tx, Revision::Fee, &ids, &lecturer).await?;
            let mut prices = if gross {
                revisions(&mut tx, Revision::Platform, &ids, &lecturer).await?
            } else {
                Default::default()
            };
            let picks = versions
                .into_iter()
                .map(|(key, revision)| {
                    let price = prices.remove(&key).flatten();
                    (key, revision, price)
                })
                .collect();
            if !prices.is_empty() {
                return Err(ReadError::Invalid);
            }
            bounded(wire_read_dao::claims(&mut tx, &lecturer, picks).await?)?
        };
        if claims.len() != expected {
            return Err(ReadError::Invalid);
        }
        super::revenue::validate_claims(&claims)?;
        let anchors = if gross {
            Anchors::load(&mut tx, &claims).await?
        } else {
            Anchors::default()
        };
        let mut bills = Bills::default();
        if !assignments {
            bills.invoices =
                bounded(wire_read_dao::invoices(&mut tx, &lecturer, from, through).await?)?;
            let invoice_ids = bills.invoices.iter().map(|(id, ..)| id.clone()).collect();
            bills.payments = bounded(
                wire_read_dao::payments(&mut tx, &lecturer, now, invoice_ids, begin, end).await?,
            )?;
            bills.repayments =
                bounded(wire_read_dao::repayments(&mut tx, &lecturer, from, through).await?)?;
        }
        tx.commit().await?;
        let data = Snapshot {
            from,
            through,
            zone,
            zone_name,
            begin,
            end,
            now,
            lecturer,
            name,
            gross,
            assignments,
            cursor,
            schedule,
            starts,
            claims,
            anchors,
            bills,
        };
        tokio::task::spawn_blocking(move || report::render(data))
            .await
            .map_err(|_| ReadError::Unavailable)?
    }
}
