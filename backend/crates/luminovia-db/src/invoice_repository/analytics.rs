//! All analytics windows are half-open in the selected scope's time zone.
mod project {
    //! Group authorized facts in integer cents and elapsed microseconds. The
    //! assignment start and the overlapping classroom time are distinct events.
    use super::{Context, Date, Facts, ReadError, Scope, Timestamp, date, midnight};
    use crate::invoice_repository::{
        period::{elapsed, minutes, stamp},
        records::cents,
    };
    use luminovia_domain::dashboard::money;
    use serde_json::{Value, json};
    use sqlx::Row;
    use std::collections::BTreeMap;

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
    fn platform_margin(gross: i128, instructor_expense: i128) -> i128 {
        gross - instructor_expense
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
    pub(super) enum Movement {
        Payment,
        Repayment,
        Receipt,
        Refund,
    }
    pub(super) struct Calendar(BTreeMap<Date, Month>);
    impl Calendar {
        pub(super) fn new(ctx: &Context) -> Result<Self, ReadError> {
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
        pub(super) fn session(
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
        pub(super) fn cash(
            &mut self,
            ctx: &Context,
            row: &sqlx::postgres::PgRow,
            movement: Movement,
        ) -> Result<(), ReadError> {
            let (at, customer, negative) = match movement {
                Movement::Payment => (stamp(row.try_get("paid_at")?)?, false, false),
                Movement::Repayment => {
                    let day = date(row.try_get("received_on")?).ok_or(ReadError::Invalid)?;
                    (midnight(day, &ctx.zone)?, false, true)
                }
                Movement::Receipt => (
                    stamp(row.try_get("paid_at")?)?,
                    true,
                    row.try_get::<Option<&str>, _>("reverses_id")?.is_some(),
                ),
                Movement::Refund => {
                    let at = match row.try_get::<Option<&str>, _>("refunded_at")? {
                        Some(at) => at,
                        None => row.try_get("created_at")?,
                    };
                    (
                        stamp(at)?,
                        true,
                        row.try_get::<Option<&str>, _>("reverses_id")?.is_none(),
                    )
                }
            };
            if at > ctx.now || at < ctx.begin || at >= ctx.end {
                return Ok(());
            }
            let b = self.month(ctx, at)?.balance(row.try_get("currency")?)?;
            let value = i128::from(cents(row.try_get("amount")?)?) * if negative { -1 } else { 1 };
            if customer {
                b.customer += value
            } else {
                b.lecturer += value
            }
            Ok(())
        }
    }
    pub(super) fn render(ctx: Context, f: Facts, mut cal: Calendar) -> Result<Vec<u8>, ReadError> {
        for (at, row) in f.claims {
            let id: &str = row.try_get("id")?;
            let period = usize::from(at >= ctx.now);
            let month = cal.month(&ctx, at)?;
            month.assignments[period] += 1;
            let b = month.balance(row.try_get("currency")?)?;
            let text = |key: &str| row.try_get::<Option<&str>, _>(key);
            let fee = if ctx.net {
                let raw = if row.try_get::<bool, _>("company_internal")? {
                    text("internal_fee")?.unwrap_or("0")
                } else {
                    text("revised_total")?
                        .or(text("total_amount")?)
                        .ok_or(ReadError::Invalid)?
                };
                let value = i128::from(cents(raw)?);
                b.net[period] += value;
                value
            } else {
                0
            };
            if ctx.gross {
                let job: &str = row.try_get("job_id")?;
                let anchor = f.anchors.owns(job, id);
                let mut gross = text("gross_total_amount")?;
                if ctx.margin() && gross.is_none() && row.try_get::<bool, _>("company_internal")? {
                    gross =
                        super::super::revenue::internal_revenue(anchor, text("internal_amount")?);
                }
                if let Some(raw) = gross {
                    let value = i128::from(cents(raw)?);
                    b.gross[period] += value;
                    if ctx.margin() {
                        b.margin += platform_margin(value, fee);
                    }
                } else if anchor != Some(false) {
                    b.missing += 1;
                }
            }
        }
        for offer in f.jobs {
            let month = cal.month(&ctx, offer.start)?;
            month.positions = month
                .positions
                .checked_add(offer.free)
                .ok_or(ReadError::Invalid)?;
        }
        let months = cal
            .0
            .into_iter()
            .map(|(day, m)| m.render(&ctx, day))
            .collect::<Result<Vec<_>, _>>()?;
        serde_json::to_vec(&json!({"time_zone":ctx.name,"can_model_pipeline":ctx.net&&ctx.scope==Scope::Staff,"months":months})).map_err(|_|ReadError::Invalid)
    }

    #[cfg(test)]
    mod tests {
        use super::platform_margin;

        #[test]
        fn internal_fee_is_the_margin_expense_and_legacy_zero_is_supported() {
            // Values are cents after parsing the major-currency fee total.
            assert_eq!(platform_margin(12_500, 3_000), 9_500);
            assert_eq!(platform_margin(12_500, 0), 12_500);
        }
    }
}
pub(super) use wire_read_dao::signatures;
mod wire_read_dao;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, parse_uuid_bytes,
    period::{bounded, date, midnight, stamp},
    vacancies,
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::json;
use sqlx::{Row, postgres::PgRow};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AnalyticsScope"))]
#[serde(rename_all = "lowercase")]
pub(crate) enum Scope {
    Personal,
    Company,
    Staff,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AnalyticsReportInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Args {
    p_scope: Scope,
    p_from: String,
    p_until: String,
    p_organisation_id: Option<String>,
}
struct Period {
    scope: Scope,
    from: Date,
    until: Date,
    org: Option<String>,
}
pub struct AnalyticsRequest(Option<Period>);
impl AnalyticsRequest {
    pub fn parse(body: &[u8], access: bool) -> Option<Self> {
        if access {
            return super::no_arguments(body).map(|_| Self(None));
        }
        let args: Args = super::arguments(body)?;
        let from = date(&args.p_from)?;
        let until = date(&args.p_until)?;
        if until <= from || from.duration_until(until).as_secs() > 731 * 86400 {
            return None;
        }
        if let Some(id) = &args.p_organisation_id {
            parse_uuid_bytes(id).ok()?;
            if args.p_scope == Scope::Personal {
                return None;
            }
        }
        Some(Self(Some(Period {
            scope: args.p_scope,
            from,
            until,
            org: args.p_organisation_id.map(|x| x.to_ascii_lowercase()),
        })))
    }
}
struct Context {
    scope: Scope,
    name: String,
    zone: TimeZone,
    begin: Timestamp,
    end: Timestamp,
    now: Timestamp,
    from: Date,
    until: Date,
    jobs: bool,
    net: bool,
    gross: bool,
    lecturer_cash: bool,
}
impl Context {
    fn margin(&self) -> bool {
        self.scope == Scope::Staff && self.net && self.gross
    }
}
#[derive(Default)]
struct Facts {
    claims: Vec<(Timestamp, PgRow)>,
    anchors: super::revenue::Anchors,
    jobs: Vec<vacancies::Offer>,
}
const DEFAULT_TIME_ZONE: &str = "Europe/Berlin";

fn resolve_time_zone(zone: Option<&str>) -> String {
    zone.map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_TIME_ZONE)
        .to_owned()
}

impl InvoiceRepository {
    pub async fn analytics(
        &self,
        session: InvoiceSession,
        request: AnalyticsRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(
                &session,
                false,
                if request.0.is_none() {
                    "/rpc/analytics_access"
                } else {
                    "/rpc/analytics_report"
                },
            )
            .await?;
        let limit = MAX_PAYMENTS as i64 + 1;
        let requested_org = request.0.as_ref().and_then(|period| period.org.as_deref());
        let actor = wire_read_dao::actor(&mut tx, requested_org).await?;
        let Some((raw_name, personal, jobs, finance, gross, organisation_zone)) = actor else {
            if request.0.is_some() {
                return Err(ReadError::Denied);
            }
            return Ok(
                br#"{"personal":false,"staff":false,"time_zone":null,"organisations":[]}"#.to_vec(),
            );
        };
        let mut name = resolve_time_zone(raw_name.as_deref());
        let Some(period) = request.0 else {
            let rows: Vec<(String, String, String, Option<String>)> =
                bounded(wire_read_dao::organisations(&mut tx, limit).await?)?;
            tx.commit().await?;
            let organisations: Vec<_> = rows.into_iter().map(|(id,name,zone,member)| {
                json!({"id":id,"name":name,"time_zone":zone,"company":member.is_some()})
            }).collect();
            return serde_json::to_vec(&json!({"personal":personal,"staff":jobs||finance,"time_zone":name,"organisations":organisations})).map_err(|_|ReadError::Invalid);
        };
        let Period {
            scope,
            from,
            until,
            org,
        } = period;
        match scope {
            Scope::Personal if !personal => return Err(ReadError::Denied),
            Scope::Staff if !jobs && !finance => return Err(ReadError::Denied),
            Scope::Company => {
                let org_zone = organisation_zone.ok_or(ReadError::Denied)?;
                name = resolve_time_zone(Some(&org_zone));
            }
            _ => {}
        }
        let zone = TimeZone::get(&name).map_err(|_| ReadError::Invalid)?;
        let begin = midnight(from, &zone)?;
        let end = midnight(until, &zone)?;
        let now = Timestamp::now();
        let net = scope == Scope::Personal || scope == Scope::Staff && finance;
        let ctx = Context {
            scope,
            name,
            zone,
            begin,
            end,
            now,
            from,
            until,
            jobs: scope == Scope::Staff && jobs,
            net,
            gross: scope == Scope::Company || scope == Scope::Staff && gross,
            lecturer_cash: net && org.is_none(),
        };
        let owner = (scope == Scope::Personal).then(|| session.actor.to_string());
        let mut facts = Facts::default();
        let start = begin.to_string();
        let stop = end.to_string();
        let mut calendar = project::Calendar::new(&ctx)?;
        let mut starts = HashMap::<String, Timestamp>::new();
        wire_read_dao::rows(
            &mut tx,
            wire_read_dao::sessions(&start, &stop, owner.as_deref(), org.as_deref(), limit),
            |row| {
                let key: &str = row.try_get("id")?;
                let at = stamp(row.try_get("starts_at")?)?;
                if let Some(first) = starts.get_mut(key) {
                    *first = (*first).min(at);
                } else {
                    starts.insert(key.to_owned(), at);
                }
                calendar.session(&ctx, at, stamp(row.try_get("ends_at")?)?)
            },
        )
        .await?;
        // Straddling slots already prove this claim belongs to an earlier period.
        starts.retain(|_, first| *first >= begin && *first < end);
        if !starts.is_empty() {
            let ids = starts.keys().map(String::as_str).collect::<Vec<_>>();
            let revisions =
                wire_read_dao::revisions(&mut tx, &ids, owner.as_deref(), org.as_deref()).await?;
            let query =
                wire_read_dao::claims(revisions, owner.as_deref(), org.as_deref(), &start, limit);
            wire_read_dao::rows(&mut tx, query, |row| {
                let key: &str = row.try_get("id")?;
                let first = starts.remove(key).ok_or(ReadError::Invalid)?;
                if !row.try_get::<bool, _>("earlier")? {
                    facts.claims.push((first, row));
                }
                Ok(())
            })
            .await?;
            if !starts.is_empty() {
                return Err(ReadError::Invalid);
            }
            if ctx.margin() {
                facts.anchors =
                    super::revenue::Anchors::load(&mut tx, facts.claims.iter().map(|(_, row)| row))
                        .await?;
            }
        }
        if ctx.jobs && now < end {
            facts.jobs = vacancies::available(
                &mut tx,
                wire_read_dao::jobs(&begin.max(now).to_string(), &stop, org.as_deref()),
                vacancies::Scope::Analytics(now),
                begin,
                end,
            )
            .await?;
        }
        if begin <= now {
            if ctx.lecturer_cash {
                wire_read_dao::rows(
                    &mut tx,
                    wire_read_dao::cash(
                        wire_read_dao::Cash::Payments,
                        &start,
                        &stop,
                        owner.as_deref(),
                        limit,
                    ),
                    |row| calendar.cash(&ctx, &row, project::Movement::Payment),
                )
                .await?;
                wire_read_dao::rows(
                    &mut tx,
                    wire_read_dao::cash(
                        wire_read_dao::Cash::Repayments,
                        &from.to_string(),
                        &until.to_string(),
                        owner.as_deref(),
                        limit,
                    ),
                    |row| calendar.cash(&ctx, &row, project::Movement::Repayment),
                )
                .await?;
            }
            if ctx.gross {
                wire_read_dao::rows(
                    &mut tx,
                    wire_read_dao::cash(
                        wire_read_dao::Cash::Receipts,
                        &start,
                        &stop,
                        org.as_deref(),
                        limit,
                    ),
                    |row| calendar.cash(&ctx, &row, project::Movement::Receipt),
                )
                .await?;
                wire_read_dao::rows(
                    &mut tx,
                    wire_read_dao::cash(
                        wire_read_dao::Cash::Refunds,
                        &start,
                        &stop,
                        org.as_deref(),
                        limit,
                    ),
                    |row| calendar.cash(&ctx, &row, project::Movement::Refund),
                )
                .await?;
            }
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || project::render(ctx, facts, calendar))
            .await
            .map_err(|_| ReadError::Unavailable)?
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_TIME_ZONE, resolve_time_zone};

    #[test]
    fn resolve_time_zone_falls_back_for_missing_or_blank_values() {
        assert_eq!(resolve_time_zone(None), DEFAULT_TIME_ZONE);
        assert_eq!(resolve_time_zone(Some("")), DEFAULT_TIME_ZONE);
        assert_eq!(resolve_time_zone(Some("   ")), DEFAULT_TIME_ZONE);
        assert_eq!(
            resolve_time_zone(Some("America/New_York")),
            "America/New_York"
        );
        assert_eq!(
            resolve_time_zone(Some("  America/New_York  ")),
            "America/New_York"
        );
    }
}
