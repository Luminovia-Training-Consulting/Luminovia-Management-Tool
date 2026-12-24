//! Offer terms, immutable accepted compensation, and reusable company presets.
//! The client can supply a plan, never the computed totals or the actor.
mod components {
    //! Commercial rules run on integer cents and rational units. A rounded
    //! display quantity must never be used to calculate the invoice amount.
    use super::{ReadError, Result, money, parse_uuid_bytes};
    use crate::invoice_repository::commission::window;
    use jiff::{Timestamp, tz::TimeZone};
    use luminovia_domain::platform_split::components::{
        self, Allocation, Amounts, Basis, Component, Slot,
    };
    use serde::Deserialize;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    const BAD: ReadError = ReadError::BadRequest;
    const MAX: i128 = 999_999_999_999;
    const MINUTE: i128 = 60_000_000;
    pub(super) fn decimal(s: &str, scale: u32) -> Result<i128> {
        let (a, b) = match s.split_once('.') {
            Some((_, "")) => return Err(BAD),
            Some(pair) => pair,
            None => (s, ""),
        };
        if a.is_empty()
            || a.len() > 10
            || b.len() > scale as usize
            || !a.bytes().chain(b.bytes()).all(|n| n.is_ascii_digit())
        {
            return Err(BAD);
        }
        let whole = a.parse::<i128>().map_err(|_| BAD)?;
        let fraction = if b.is_empty() {
            0
        } else {
            b.parse::<i128>().map_err(|_| BAD)?
        };
        Ok(whole * 10i128.pow(scale) + fraction * 10i128.pow(scale - b.len() as u32))
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Configuration {
        unit_minutes: u16,
        components: Vec<Value>,
    }

    struct Line<'a> {
        raw: &'a Value,
        basis: &'a str,
        onsite: bool,
        treatment: &'a str,
        customer: i128,
        agreed: i128,
        quantity: i128,
        overrides: Option<BTreeMap<&'a str, i128>>,
    }
    fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
        v.get(k).and_then(Value::as_str).ok_or(BAD)
    }
    fn line(v: &Value) -> Result<Line<'_>> {
        if v.as_object().ok_or(BAD)?.keys().any(|k| {
            !matches!(
                k.as_str(),
                "kind"
                    | "label"
                    | "basis"
                    | "treatment"
                    | "customer_rate"
                    | "agreed_rate"
                    | "quantity"
                    | "reason"
                    | "session_rates"
            )
        }) {
            return Err(BAD);
        }
        let kind = text(v, "kind")?;
        let onsite = kind == "on_site";
        let basis = text(v, "basis")?;
        let label = text(v, "label")?;
        let reason = text(v, "reason")?;
        let treatment = text(v, "treatment")?;
        if !matches!(
            kind,
            "on_site"
                | "travel"
                | "mileage"
                | "accommodation"
                | "preparation"
                | "examination"
                | "assessment"
                | "materials"
                | "administration"
                | "paid_travel_time"
                | "cancellation"
                | "other"
        ) || !matches!(
            basis,
            "course"
                | "assignment"
                | "session"
                | "teaching_day"
                | "teaching_hour"
                | "teaching_unit"
                | "physical_day"
                | "physical_session"
                | "kilometre"
                | "night"
                | "fixed_total"
                | "agreed_quantity"
        ) || (onsite
            && !matches!(
                basis,
                "physical_day" | "physical_session" | "assignment" | "fixed_total"
            ))
            || label.chars().count() > 160
            || reason.chars().count() > 500
            || (kind == "other" && label.trim().is_empty())
        {
            return Err(BAD);
        }
        let customer = decimal(text(v, "customer_rate")?, 2)?;
        let agreed = match treatment {
            "custom" | "fixed_platform" if !reason.trim().is_empty() => {
                decimal(text(v, "agreed_rate")?, 2)?
            }
            "commission" | "pass_through" if v.get("agreed_rate").is_none() => 0,
            _ => return Err(BAD),
        };
        if agreed > customer {
            return Err(BAD);
        }
        let quantity = if matches!(basis, "kilometre" | "night" | "agreed_quantity") {
            let q = decimal(text(v, "quantity")?, 3)?;
            if reason.trim().is_empty()
                || !(1..=100_000_000).contains(&q)
                || (basis == "night" && q % 1000 != 0)
            {
                return Err(BAD);
            }
            q
        } else if v.get("quantity").is_some() {
            return Err(BAD);
        } else {
            1000
        };
        let overrides = if let Some(rates) = v.get("session_rates") {
            if !onsite
                || basis != "physical_session"
                || !matches!(treatment, "commission" | "pass_through")
                || reason.trim().is_empty()
            {
                return Err(BAD);
            }
            let mut map = BTreeMap::new();
            for (id, rate) in rates.as_object().ok_or(BAD)? {
                parse_uuid_bytes(id).map_err(|_| BAD)?;
                if id.bytes().any(|c| c.is_ascii_uppercase()) {
                    return Err(BAD);
                }
                map.insert(id.as_str(), decimal(rate.as_str().ok_or(BAD)?, 2)?);
            }
            Some(map)
        } else {
            None
        };
        Ok(Line {
            raw: v,
            basis,
            onsite,
            treatment,
            customer,
            agreed,
            quantity,
            overrides,
        })
    }

    fn config(raw: &Value) -> Result<Configuration> {
        if !raw.is_object() {
            return Err(BAD);
        }
        let c: Configuration = serde_json::from_value(raw.clone()).map_err(|_| BAD)?;
        if !(1..=1440).contains(&c.unit_minutes) || c.components.len() > 24 {
            return Err(BAD);
        }
        Ok(c)
    }
    fn lines(c: &Configuration) -> Result<Vec<Line<'_>>> {
        let rows = c.components.iter().map(line).collect::<Result<Vec<_>>>()?;
        if rows.iter().filter(|l| l.onsite).count() > 1 {
            return Err(BAD);
        }
        Ok(rows)
    }
    pub(super) fn preset(raw: &Value) -> Result<()> {
        if lines(&config(raw)?)?.iter().any(|l| l.overrides.is_some()) {
            return Err(BAD);
        }
        Ok(())
    }

    pub(super) struct Terms<'a> {
        pub currency: &'a str,
        pub zone: &'a str,
        pub capacity: i32,
        pub gross: i128,
        pub net: i128,
        pub slots: &'a [Value],
    }

    pub(super) fn calculate(t: &Terms<'_>, plan: &Value) -> Result<Option<Value>> {
        if plan
            .as_object()
            .ok_or(BAD)?
            .keys()
            .any(|k| k != "configuration" && k != "unpaid_breaks")
        {
            return Err(BAD);
        }
        if !(0..=MAX).contains(&t.gross) || !(0..=t.gross).contains(&t.net) {
            return Err(ReadError::Invalid);
        }
        let c = config(&plan["configuration"])?;
        let zone = TimeZone::get(t.zone).map_err(|_| ReadError::Invalid)?;
        let empty = json!({});
        let breaks = plan
            .get("unpaid_breaks")
            .unwrap_or(&empty)
            .as_object()
            .ok_or(BAD)?;
        let mut ids = BTreeMap::new();
        let mut slots = Vec::with_capacity(t.slots.len());
        for slot in t.slots {
            let id = text(slot, "id")?;
            ids.insert(id, slots.len());
            let start = text(slot, "starts_at")?
                .parse::<Timestamp>()
                .map_err(|_| BAD)?;
            let end = text(slot, "ends_at")?
                .parse::<Timestamp>()
                .map_err(|_| BAD)?;
            if zone
                .to_datetime(start)
                .date()
                .duration_until(zone.to_datetime(end).date())
                .as_secs()
                > 366 * 86400
            {
                return Err(BAD);
            }
            let unpaid_minutes = match breaks.get(id) {
                None => 0,
                Some(Value::String(s)) if s.len() <= 6 => {
                    u32::try_from(decimal(s, 0)?).map_err(|_| BAD)?
                }
                Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(BAD)?,
            };
            slots.push(Slot {
                time: window(&zone, start, end)?,
                physical: slot["physical"].as_bool().ok_or(BAD)?,
                unpaid_minutes,
            });
        }
        if breaks.keys().any(|k| !ids.contains_key(k.as_str())) {
            return Err(BAD);
        }
        let rows = lines(&c)?;
        let overrides = rows
            .iter()
            .map(|l| {
                l.overrides
                    .iter()
                    .flatten()
                    .map(|(key, rate)| Ok((*ids.get(key).ok_or(BAD)?, *rate as i64)))
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        let items = rows
            .iter()
            .zip(&overrides)
            .map(|(l, rates)| {
                let basis = match l.basis {
                    "course" => Basis::Course,
                    "session" => Basis::Session,
                    "teaching_day" => Basis::Day,
                    "teaching_hour" => Basis::Hour,
                    "teaching_unit" => Basis::Unit,
                    "physical_day" => Basis::PhysicalDay,
                    "physical_session" => Basis::PhysicalSession,
                    "kilometre" | "agreed_quantity" => Basis::Thousandths(l.quantity as u32),
                    "night" => Basis::Nights((l.quantity / 1000) as u32),
                    "assignment" | "fixed_total" => Basis::Once,
                    _ => return Err(BAD),
                };
                let allocation = match l.treatment {
                    "pass_through" => Allocation::PassThrough,
                    "commission" => Allocation::Commission,
                    "custom" => Allocation::Lecturer(l.agreed as i64),
                    "fixed_platform" => Allocation::Platform(l.agreed as i64),
                    _ => return Err(BAD),
                };
                Ok(Component {
                    basis,
                    allocation,
                    customer_rate: l.customer as i64,
                    on_site: l.onsite,
                    overrides: rates,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let quote = components::calculate(
            Amounts {
                customer: t.gross as i64,
                lecturer: t.net as i64,
            },
            t.capacity.try_into().map_err(|_| BAD)?,
            c.unit_minutes,
            &slots,
            &items,
        )
        .map_err(|_| BAD)?;
        if rows.is_empty() {
            return Ok(None);
        }
        let mut output = Vec::new();
        for ((line, n), amount) in rows.iter().zip(quote.millionths).zip(quote.lines) {
            let mut v = line.raw.clone();
            v["units"] = json!(n as f64 / 1_000_000.);
            v["customer_amount"] = money(amount.customer.into())?;
            v["lecturer_amount"] = money(amount.lecturer.into())?;
            v["platform_amount"] = money(amount.platform().into())?;
            output.push(v);
        }
        Ok(Some(
            json!({"components":output,"base_customer":money(t.gross)?,"base_lecturer":money(t.net)?,
        "customer_total":money(quote.total.customer.into())?,"lecturer_total":money(quote.total.lecturer.into())?,
        "platform_total":money(quote.total.platform().into())?,
        "paid_teaching_minutes":quote.paid_micros as f64/MINUTE as f64,"teaching_days":quote.teaching_days,
        "physical_days":quote.physical_days,"currency":t.currency}),
        ))
    }

    pub(super) fn validate(raw: &Value) -> Result<()> {
        lines(&config(raw)?)?;
        Ok(())
    }
}
pub(crate) mod defaults;
pub(crate) mod edit;
pub use edit::commission_quote_signatures;
pub(super) use edit::percent_split;
mod defaults_dao;
mod edit_dao;
pub(crate) mod internal;
pub(crate) mod policy;
mod policy_dao;
mod presets;
mod presets_dao;
pub(super) mod quote {
    //! Resolve an offer from stored terms, schedule and one candidate's policy.
    use super::{super::commission::window, *};
    use jiff::tz::TimeZone;
    use luminovia_domain::platform_split::{Budget, RateUnit, Schedule};

    pub(in crate::invoice_repository) struct Offer<'a> {
        row: &'a PgRow,
        plan: Option<Value>,
        slots: Vec<Value>,
        unit: RateUnit,
        schedule: Schedule,
    }
    fn cash(row: &PgRow, key: &str) -> Result<Option<i64>> {
        row.try_get::<Option<&str>, _>(key)?.map(cents).transpose()
    }
    fn schedule_terms(
        row: &PgRow,
        times: &[(jiff::Timestamp, jiff::Timestamp)],
    ) -> Result<(RateUnit, Schedule)> {
        let zone = TimeZone::get(text(row, "time_zone")?).map_err(|_| INVALID)?;
        let sessions = times
            .iter()
            .map(|&(start, end)| window(&zone, start, end))
            .collect::<Result<Vec<_>>>()?;
        let schedule = Schedule::from_sessions(&sessions).map_err(|_| INVALID)?;
        let unit = RateUnit::from_code(text(row, "rate_unit")?).ok_or(INVALID)?;
        Ok((unit, schedule))
    }

    // A basis-point approximation of a fixed share can shift the payout by
    // several cents. Use the same exact amounts as the acceptance path.
    pub(super) fn preview_net(
        row: &PgRow,
        times: &[(jiff::Timestamp, jiff::Timestamp)],
        gross: i64,
    ) -> Result<Option<i64>> {
        let budget = Budget {
            rate: cents(text(row, "gross_amount")?)?,
            total: gross,
        };
        if let Some(total) = cash(row, "platform_share_fixed_total")? {
            return Ok(budget.fixed(total).ok().map(|s| s.lecturer.total));
        }
        if let Some(rate) = cash(row, "platform_share_per_teaching_day")? {
            if times.is_empty() {
                return Ok(None);
            }
            let (unit, schedule) = schedule_terms(row, times)?;
            return Ok(budget
                .daily(rate, unit, schedule)
                .ok()
                .map(|s| s.lecturer.total));
        }
        let percent = cash(row, "regular_percent")?.unwrap_or(5000);
        luminovia_domain::platform_split::lecturer_share(gross, percent)
            .map(Some)
            .map_err(|_| INVALID)
    }

    impl<'a> Offer<'a> {
        pub(in crate::invoice_repository) fn from_times(
            row: &'a PgRow,
            rows: &[PgRow],
            times: &[(jiff::Timestamp, jiff::Timestamp)],
        ) -> Result<Self> {
            if rows.len() != times.len() {
                return Err(INVALID);
            }
            let (unit, schedule) = schedule_terms(row, times)?;
            let plan = row
                .try_get::<Option<&str>, _>("training_components")?
                .map(parse)
                .transpose()?;
            let slots = if plan.is_some() {
                format_slots(rows, text(row, "delivery_type")? == "onsite")?
            } else {
                vec![]
            };
            Ok(Self {
                row,
                plan,
                slots,
                unit,
                schedule,
            })
        }
        fn base(&self, person: &PgRow) -> Result<Option<Budget>> {
            let row = self.row;
            if row.try_get::<Option<&str>, _>("pricing_mode")? != Some("role_split") {
                return Ok(Some(Budget {
                    rate: cents(text(row, "amount")?)?,
                    total: cents(text(row, "total_amount")?)?,
                }));
            }
            let budget = Budget {
                rate: cents(text(row, "gross_amount")?)?,
                total: cents(text(row, "gross_total_amount")?)?,
            };
            if let Some(total) = cash(row, "platform_share_fixed_total")? {
                return Ok(budget.fixed(total).ok().map(|s| s.lecturer));
            }
            if let Some(rate) = cash(row, "platform_share_per_teaching_day")? {
                return Ok(budget
                    .daily(rate, self.unit, self.schedule)
                    .ok()
                    .map(|s| s.lecturer));
            }
            let percent = if cash(row, "platform_percent_override")?.is_some() {
                cash(row, "regular_percent")?
            } else {
                match person.try_get::<Option<&str>, _>("mode")? {
                    None => Some(
                        cash(
                            row,
                            if person.try_get("senior")? {
                                "senior_percent"
                            } else {
                                "regular_percent"
                            },
                        )?
                        .unwrap_or(5000),
                    ),
                    Some("percent") => cash(person, "percent")?,
                    Some("daily") => {
                        if text(person, "currency")? != text(row, "currency")? {
                            return Ok(None);
                        }
                        return Ok(budget
                            .lecturer_daily(
                                cents(text(person, "daily_rate")?)?,
                                self.unit,
                                self.schedule,
                            )
                            .ok());
                    }
                    _ => return Err(INVALID),
                }
            };
            percent
                .map(|p| edit::percent_split(budget, p).map(|split| split.lecturer))
                .transpose()
        }
        pub(in crate::invoice_repository) fn for_teacher(
            &self,
            person: &PgRow,
        ) -> Result<Option<Budget>> {
            Ok(self.resolved(person)?.map(|(net, _)| net))
        }
        pub(in crate::invoice_repository) fn resolved(
            &self,
            person: &PgRow,
        ) -> Result<Option<(Budget, Option<Value>)>> {
            let mut calculation = None;
            let Some(mut net) = self.base(person)? else {
                return Ok(None);
            };
            if let Some(plan) = &self.plan {
                let row = self.row;
                let terms = components::Terms {
                    gross: i128::from(cents(text(row, "gross_total_amount")?)?),
                    net: net.total.into(),
                    slots: &self.slots,
                    zone: text(row, "time_zone")?,
                    capacity: row.try_get("capacity")?,
                    currency: text(row, "currency")?,
                };
                match components::calculate(&terms, plan) {
                    Ok(Some(detail)) => {
                        net.total = cents(&detail["lecturer_total"].to_string())?;
                        calculation = Some(detail);
                        if matches!(self.unit, RateUnit::Course) {
                            net.rate = net.total
                        }
                    }
                    Ok(None) => {}
                    Err(ReadError::BadRequest | ReadError::Invalid) => return Ok(None),
                    Err(e) => return Err(e),
                }
            }
            Ok(Some((net, calculation)))
        }
    }
}
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::bounded,
    records::{cents, instant},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

const OFFER: &str = "/rest/v1/rpc/training_offer_compensation";
const PRESETS: &str = "/rest/v1/rpc/training_commercial_presets";
const PERSONAL: &str = "/rest/v1/rpc/training_assignment_compensation";
const DEFAULTS: &str = "/rest/v1/rpc/configure_compensation_policy";
const ACCESS: &str = "/rest/v1/rpc/commission_access";
const POLICY: &str = "/rest/v1/rpc/commission_offer_policy";
const TEACHER: &str = "/rest/v1/rpc/lecturer_compensation";
const SET_TEACHER: &str = "/rest/v1/rpc/save_lecturer_compensation";
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PricingTeacherKeyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Teacher {
    p_user_id: String,
}
const PERCENT: &str = "/rest/v1/rpc/set_job_commission";
const DAILY: &str = "/rest/v1/rpc/set_job_commission_daily";
const FIXED: &str = "/rest/v1/rpc/set_job_commission_fixed_total";
const INTERNAL: &str = "/rest/v1/rpc/internal_course_price";
const PRICES: &str = "/rest/v1/rpc/save_internal_course_prices";
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PricingJobKeyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Job {
    p_job_id: String,
}
pub const PRICING_ROUTES: &[&str] = &[
    OFFER,
    PRESETS,
    PERSONAL,
    INTERNAL,
    PRICES,
    ACCESS,
    POLICY,
    TEACHER,
    SET_TEACHER,
    DEFAULTS,
    PERCENT,
    DAILY,
    FIXED,
];
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TrainingOfferCompensationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Offer {
    p_job_id: String,
    p_action: String,
    p_expected_version: Option<i32>,
    p_payload: Option<Value>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TrainingCommercialPresetsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Preset {
    p_organisation_id: String,
    p_action: String,
    p_preset_id: Option<String>,
    p_expected_revision: Option<i32>,
    p_payload: Option<Value>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "TrainingAssignmentCompensationInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Claim {
    p_claim_id: String,
}
enum Action {
    Defaults(defaults::Defaults),
    Commission(edit::Request),
    Access,
    Policy(String),
    Teacher(String),
    SetTeacher(policy::Payment),
    Internal(String),
    Prices(internal::Batch),
    Offer(Offer),
    Preset(Preset),
    Own(String),
}
pub struct PricingRequest(Action);
impl PricingRequest {
    pub fn parse(path: &str, body: &[u8]) -> Option<Self> {
        let action = match path {
            PERCENT | DAILY | FIXED => Action::Commission(edit::Request::parse(path, body)?),
            DEFAULTS => Action::Defaults(arguments(body)?),
            ACCESS => {
                if !body.is_empty() {
                    super::no_arguments(body)?;
                }
                Action::Access
            }
            POLICY => {
                let job: Job = arguments(body)?;
                parse_uuid_bytes(&job.p_job_id).ok()?;
                Action::Policy(job.p_job_id)
            }
            TEACHER => {
                let t: Teacher = arguments(body)?;
                parse_uuid_bytes(&t.p_user_id).ok()?;
                Action::Teacher(t.p_user_id)
            }
            SET_TEACHER => {
                let p: policy::Payment = arguments(body)?;
                parse_uuid_bytes(&p.p_user_id).ok()?;
                Action::SetTeacher(p)
            }
            INTERNAL => {
                let job: Job = arguments(body)?;
                parse_uuid_bytes(&job.p_job_id).ok()?;
                Action::Internal(job.p_job_id)
            }
            PRICES => Action::Prices(arguments(body)?),
            PERSONAL => {
                let c: Claim = arguments(body)?;
                parse_uuid_bytes(&c.p_claim_id).ok()?;
                Action::Own(c.p_claim_id)
            }
            OFFER => {
                let o: Offer = arguments(body)?;
                parse_uuid_bytes(&o.p_job_id).ok()?;
                if !matches!(o.p_action.as_str(), "read" | "preview" | "save") {
                    return None;
                }
                Action::Offer(o)
            }
            PRESETS => {
                let p: Preset = arguments(body)?;
                parse_uuid_bytes(&p.p_organisation_id).ok()?;
                if let Some(id) = &p.p_preset_id {
                    parse_uuid_bytes(id).ok()?;
                }
                if !matches!(p.p_action.as_str(), "list" | "save" | "archive") {
                    return None;
                }
                Action::Preset(p)
            }
            _ => return None,
        };
        Some(Self(action))
    }
}
pub(super) fn money(cents: i128) -> Result<Value> {
    Ok(Value::Number(
        luminovia_domain::dashboard::money(cents.try_into().map_err(|_| INVALID)?)
            .map_err(|_| INVALID)?,
    ))
}
fn text<'a>(row: &'a PgRow, name: &str) -> Result<&'a str> {
    Ok(row.try_get(name)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn number(v: &Value) -> Result<Value> {
    if v.is_number() {
        return Ok(v.clone());
    }
    v.as_str()
        .ok_or(INVALID)?
        .parse::<serde_json::Number>()
        .map(Value::Number)
        .map_err(|_| INVALID)
}
async fn personal(db: &mut PgConnection, id: &str) -> Result<Value> {
    let Some(row) = crate::invoice_repository::projection_dao::pricing_personal_for_id(id)
        .row_optional(db)
        .await?
    else {
        return Ok(Value::Null);
    };
    let snapshot = parse(text(&row, "training_snapshot")?)?;
    // Deliberately allowlist only the teacher's own amounts.
    let mut lines = Vec::new();
    for v in snapshot["components"].as_array().ok_or(INVALID)? {
        lines.push(json!({"kind":v["kind"],"label":v["label"],"basis":v["basis"],"units":number(&v["units"])?,"amount":number(&v["lecturer_amount"])?}));
    }
    Ok(
        json!({"currency":text(&row,"currency")?,"base_amount":number(&snapshot["base_lecturer"])?,
        "total_amount":money(cents(text(&row,"lecturer_net_total_amount")?)?.into())?,"components":lines}),
    )
}
async fn audit(db: &mut PgConnection, event: &str, id: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::PRICE_AUDIT
        .record(db, event, id, &details)
        .await?;
    Ok(())
}
pub(super) async fn schedule(db: &mut PgConnection, id: &str, onsite: bool) -> Result<Vec<Value>> {
    format_slots(&schedule_rows(db, id).await?.rows, onsite)
}
async fn schedule_rows(db: &mut PgConnection, id: &str) -> Result<super::scheduled::OrderedSlots> {
    let slots = crate::invoice_repository::projection_dao::pricing_slots_bounded_by_job_id(id)
        .row_all(db)
        .await?;
    super::scheduled::OrderedSlots::new(slots)
}
fn format_slots(slots: &[PgRow], onsite: bool) -> Result<Vec<Value>> {
    slots.iter().map(|s|{
        let default=s.try_get::<Option<&str>,_>("mode")?;
        let mode=if s.try_get::<Option<bool>,_>("overrides_enabled")?==Some(true){s.try_get::<Option<&str>,_>("override_mode")?.or(default)}else{default};
        Ok(json!({"id":text(s,"id")?,"starts_at":instant(text(s,"starts_at")?)?,"ends_at":instant(text(s,"ends_at")?)?,
            "physical":mode.map_or(onsite,|m|matches!(m,"hybrid"|"onsite"))}))
    }).collect()
}
async fn accepted(db: &mut PgConnection, id: &str) -> Result<Vec<Value>> {
    let data = bounded(
        crate::invoice_repository::projection_dao::pricing_accepted_bounded_by_job_id(id)
            .row_all(db)
            .await?,
    )?;
    data.iter().map(|r|Ok(json!({"claim_id":text(r,"claim_id")?,"snapshot":parse(text(r,"training_snapshot")?)?}))).collect()
}

// Only handlers that supply a fully resolved split, or copy a previously
// resolved one without modifying its inputs, may select the Rust writer.
pub(super) async fn resolved_split(db: &mut PgConnection) -> Result<()> {
    local_context!(db, "offer_split" => "rust-v1").await?;
    Ok(())
}
async fn save(db: &mut PgConnection, id: &str, version: i32, plan: &Value) -> Result<i32> {
    let next = version.checked_add(1).ok_or(INVALID)?;
    // Claim acceptance locks this same job. Recheck the version before any
    // change and roll the whole transaction back on conflict.
    let locked: Option<i32> = crate::invoice_repository::projection_dao::price_job_for_id(id)
        .scalar_optional(&mut *db)
        .await?;
    if locked != Some(version) {
        return Err(ReadError::Conflict);
    }
    resolved_split(db).await?;
    let changed = crate::invoice_repository::mutation_dao::update_price_offer(
        &mut *db,
        id,
        (!plan.is_null()).then(|| plan.to_string()),
        jiff::Timestamp::now().to_string(),
    )
    .await?;
    if changed.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    let updated =
        crate::invoice_repository::capacity_dao::revise(db, id, version, next, false).await?;
    if updated.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    audit(
        db,
        "job.commercial_components_saved",
        id,
        json!({"terms_version":next}),
    )
    .await?;
    Ok(next)
}
pub(super) async fn offer(db: &mut PgConnection, o: Offer) -> Result<Value> {
    let Some(row) =
        crate::invoice_repository::projection_dao::pricing_jobs_for_id_details(&o.p_job_id)
            .row_optional(&mut *db)
            .await?
    else {
        return Ok(Value::Null);
    };
    let id = text(&row, "id")?;
    let mut version: i32 = row.try_get("terms_version")?;
    let editable = matches!(text(&row, "status")?, "draft" | "published")
        && !row.try_get::<bool, _>("claimed")?;
    let reading = o.p_action == "read";
    if !reading && (!editable || o.p_expected_version != Some(version)) {
        return Err(ReadError::Conflict);
    }
    let slots = schedule_rows(db, id).await?;
    let sessions = format_slots(&slots.rows, text(&row, "delivery_type")? == "onsite")?;
    let mut plan = row
        .try_get::<Option<&str>, _>("training_components")?
        .map(parse)
        .transpose()?
        .unwrap_or(Value::Null);
    let mut preview = None;
    'preview: {
        if !editable || (reading && plan.is_null()) {
            break 'preview;
        }
        let gross = cents(text(&row, "gross_total_amount")?)?;
        let Some(net) = quote::preview_net(&row, &slots.times, gross)? else {
            // A stale schedule may no longer cover the daily share. Preserve
            // read access to the saved plan, but never save a fabricated quote.
            if !reading {
                return Err(BAD);
            }
            break 'preview;
        };
        let terms = components::Terms {
            gross: i128::from(gross),
            net: i128::from(net),
            slots: &sessions,
            zone: text(&row, "time_zone")?,
            capacity: row.try_get("capacity")?,
            currency: text(&row, "currency")?,
        };
        if reading {
            preview = match components::calculate(&terms, &plan) {
                Err(ReadError::BadRequest) => None, // Stale timetable. Keep the saved plan editable.
                result => result?,
            };
        } else {
            let mut proposed = o.p_payload.ok_or(BAD)?;
            preview = components::calculate(&terms, &proposed)?;
            if preview.is_none() {
                proposed = Value::Null;
            } else if proposed.get("unpaid_breaks").is_none() {
                proposed["unpaid_breaks"] = json!({});
            }
            if proposed != plan && o.p_action == "save" {
                version = save(db, id, version, &proposed).await?;
            }
            plan = proposed;
        }
    }
    Ok(
        json!({"job_id":id,"organisation_id":text(&row,"organisation_id")?,"currency":text(&row,"currency")?,
        "terms_version":version,"editable":editable,"base_rate":text(&row,"gross_amount")?,"rate_unit":text(&row,"rate_unit")?,
        "plan":plan,"preview":preview,"accepted":accepted(db,id).await?,"sessions":sessions}),
    )
}

impl InvoiceRepository {
    pub async fn pricing(
        &self,
        session: InvoiceSession,
        request: PricingRequest,
    ) -> Result<Vec<u8>> {
        let (path, write) = match &request.0 {
            Action::Offer(o) => ("/rpc/training_offer_compensation", o.p_action == "save"),
            Action::Preset(p) => ("/rpc/training_commercial_presets", p.p_action != "list"),
            Action::Commission(c) => (c.path, true),
            Action::Defaults(_) => ("/rpc/configure_compensation_policy", true),
            Action::Access => ("/rpc/commission_access", false),
            Action::Policy(_) => ("/rpc/commission_offer_policy", false),
            Action::Teacher(_) => ("/rpc/lecturer_compensation", false),
            Action::SetTeacher(_) => ("/rpc/save_lecturer_compensation", true),
            Action::Internal(_) => ("/rpc/internal_course_price", false),
            Action::Prices(_) => ("/rpc/save_internal_course_prices", true),
            Action::Own(_) => ("/rpc/training_assignment_compensation", false),
        };
        let mut tx = self.transaction(&session, false, path, write).await?;
        if !matches!(
            request.0,
            Action::Own(_) | Action::Access | Action::Policy(_)
        ) {
            use crate::invoice_repository::row_dao;
            let check = if matches!(request.0, Action::Commission(_)) {
                row_dao::commission_writer()
            } else if write {
                row_dao::pricing_writer()
            } else {
                row_dao::pricing_admin()
            };
            if !check
                .optional(&mut tx)
                .await?
                .map(|r| r.try_get::<bool, _>(0))
                .transpose()?
                .unwrap_or(false)
            {
                return Err(ReadError::Denied);
            }
        }
        let value = match request.0 {
            Action::Commission(c) => edit::save(&mut tx, c).await?,
            Action::Defaults(d) => defaults::save(&mut tx, d).await?,
            Action::Access => policy::access(&mut tx).await?,
            Action::Policy(id) => policy::offer(&mut tx, &id).await?,
            Action::Teacher(id) => policy::teacher(&mut tx, &id, None).await?,
            Action::SetTeacher(p) => policy::teacher(&mut tx, &p.p_user_id, Some(&p)).await?,
            Action::Internal(id) => internal::read(&mut tx, &id).await?,
            Action::Prices(batch) => internal::save(&mut tx, batch).await?,
            Action::Own(id) => personal(&mut tx, &id).await?,
            Action::Offer(o) => offer(&mut tx, o).await?,
            Action::Preset(p) => presets::apply(&mut tx, p).await?,
        };
        let payload = serde_json::to_vec(&value).map_err(|_| INVALID)?;
        tx.commit().await?;
        Ok(payload)
    }
}

pub(super) fn validate_configuration(raw: &Value) -> Result<()> {
    components::validate(raw)
}

/// Imports are insert-only. A retry may recognise an identical price, but
/// never replace a different negotiated amount or its calculation.
pub(super) async fn import_revenue(
    db: &mut sqlx::PgConnection,
    job: &str,
    cents: u32,
) -> Result<()> {
    let price = money(cents.into())?;
    let batch = serde_json::from_value(
        serde_json::json!({"p_prices":[{"job_id":job,"amount":price,"expected":null}]}),
    )
    .map_err(|_| INVALID)?;
    internal::save(db, batch).await?;
    Ok(())
}

/// Configure new offers in the creating transaction. Use the same amount
/// precision, policy fallback and schedule calculation as subsequent edits.
pub(super) async fn configure(
    db: &mut PgConnection,
    key: &str,
    payload: &Value,
    percent: &Value,
) -> Result<()> {
    let mut p = json!({"p_job_id":key,"p_gross_amount":payload["gross_amount"],"p_gross_total_amount":payload["gross_total_amount"]});
    let mut clear_daily = false;
    let route = match (
        payload.get("platform_share_fixed_total"),
        payload.get("platform_share_per_teaching_day"),
        percent.is_null(),
    ) {
        (Some(v), None, true) => {
            p["p_platform_share_fixed_total"] = v.clone();
            FIXED
        }
        (None, Some(v), true) if v.is_null() => {
            p["p_platform_percent"] = Value::Null;
            clear_daily = true;
            PERCENT
        }
        (None, Some(v), true) => {
            p["p_platform_share_per_teaching_day"] = v.clone();
            DAILY
        }
        (None, None, _) => {
            p["p_platform_percent"] = percent.clone();
            PERCENT
        }
        _ => return Err(BAD),
    };
    let mut change = edit::Request::parse(route, p.to_string().as_bytes()).ok_or(BAD)?;
    change.clear_daily = clear_daily;
    edit::save(db, change).await?;
    Ok(())
}

pub(super) async fn apply_preset(
    db: &mut PgConnection,
    key: &str,
    version: i32,
    configuration: Value,
) -> Result<()> {
    let receipt = offer(
        db,
        Offer {
            p_job_id: key.into(),
            p_action: "save".into(),
            p_expected_version: Some(version),
            p_payload: Some(json!({"configuration":configuration,"unpaid_breaks":{}})),
        },
    )
    .await?;
    if receipt.is_null() {
        return Err(BAD);
    }
    Ok(())
}
pub(super) async fn in_plan(db: &mut PgConnection, path: &str, args: Value) -> Result<Value> {
    match path {
        ACCESS if args.as_object().is_some_and(|map| map.is_empty()) => policy::access(db).await,
        DEFAULTS => {
            let input = super::nested::decode(args).ok_or(BAD)?;
            if crate::invoice_repository::projection_dao::pricing_writer()
                .scalar_optional::<bool>(&mut *db)
                .await?
                != Some(true)
            {
                return Err(ReadError::Denied);
            }
            defaults::save(db, input).await
        }
        _ => Err(BAD),
    }
}
