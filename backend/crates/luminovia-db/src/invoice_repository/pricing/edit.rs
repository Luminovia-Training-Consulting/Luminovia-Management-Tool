//! Changes to an unaccepted offer. Lock the job before resolving inherited
//! shares and never accept calculated lecturer amounts from a browser.
use super::{
    BAD, DAILY, FIXED, INVALID, PERCENT, ReadError, Result, arguments, bounded, cents,
    parse_uuid_bytes, text,
};
use crate::invoice_repository::commission::daily_split;
use luminovia_domain::platform_split::{Budget, Split, lecturer_share};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgConnection, Row, postgres::PgRow};

pub(super) struct Request {
    pub path: &'static str,
    pub(super) id: String,
    pub(super) budget: Budget,
    pub(super) percent: Option<i64>,
    pub(super) daily: Option<i64>,
    pub(super) fixed: Option<i64>,
    pub(super) clear_daily: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetJobCommissionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct PercentContract {
    p_job_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    p_gross_amount: serde_json::Number,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    p_gross_total_amount: serde_json::Number,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(type = "number | null", optional))]
    p_platform_percent: Option<serde_json::Number>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetJobCommissionDailyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct DailyContract {
    p_job_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    p_gross_amount: serde_json::Number,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    p_gross_total_amount: serde_json::Number,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    p_platform_share_per_teaching_day: serde_json::Number,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SetJobCommissionFixedTotalInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct FixedContract {
    p_job_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    p_gross_amount: serde_json::Number,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    p_gross_total_amount: serde_json::Number,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    p_platform_share_fixed_total: serde_json::Number,
}
fn scaled_num(n: &serde_json::Number, max: i64) -> Option<i64> {
    let cents = luminovia_domain::dashboard::cents(n).ok()?;
    (0..=max).contains(&cents).then_some(cents)
}
fn parse_budget(
    job_id: String,
    rate: &serde_json::Number,
    total: &serde_json::Number,
) -> Option<(String, Budget)> {
    parse_uuid_bytes(&job_id).ok()?;
    let budget = Budget {
        rate: scaled_num(rate, MAX)?,
        total: scaled_num(total, MAX)?,
    };
    if budget.rate == 0 || budget.total == 0 {
        return None;
    }
    Some((job_id, budget))
}
const MAX: i64 = 999_999_999_999;
impl Request {
    pub fn parse(path: &str, body: &[u8]) -> Option<Self> {
        let (route, id, budget, percent, daily, fixed) = match path {
            PERCENT => {
                let raw: PercentContract = arguments(body)?;
                let (id, budget) =
                    parse_budget(raw.p_job_id, &raw.p_gross_amount, &raw.p_gross_total_amount)?;
                let percent = match raw.p_platform_percent.as_ref() {
                    Some(n) => Some(scaled_num(n, 10_000)?),
                    None => None,
                };
                ("/rpc/set_job_commission", id, budget, percent, None, None)
            }
            DAILY => {
                let raw: DailyContract = arguments(body)?;
                let (id, budget) =
                    parse_budget(raw.p_job_id, &raw.p_gross_amount, &raw.p_gross_total_amount)?;
                let daily = Some(scaled_num(&raw.p_platform_share_per_teaching_day, MAX)?);
                (
                    "/rpc/set_job_commission_daily",
                    id,
                    budget,
                    None,
                    daily,
                    None,
                )
            }
            FIXED => {
                let raw: FixedContract = arguments(body)?;
                let (id, budget) =
                    parse_budget(raw.p_job_id, &raw.p_gross_amount, &raw.p_gross_total_amount)?;
                let fixed = Some(scaled_num(&raw.p_platform_share_fixed_total, budget.total)?);
                (
                    "/rpc/set_job_commission_fixed_total",
                    id,
                    budget,
                    None,
                    None,
                    fixed,
                )
            }
            _ => return None,
        };
        Some(Self {
            path: route,
            id,
            budget,
            percent,
            daily,
            fixed,
            clear_daily: false,
        })
    }
}
fn previous(row: &PgRow, key: &str) -> Result<Option<i64>> {
    row.try_get::<Option<&str>, _>(key)?.map(cents).transpose()
}
pub(super) fn decimal(n: i64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}
pub(super) struct Terms {
    pub(super) regular: i64,
    pub(super) senior: i64,
    pub(super) policy: i32,
    pub(super) split: Split,
}
impl Terms {
    fn unchanged(&self, r: &Request, row: &PgRow) -> Result<bool> {
        Ok(
            row.try_get::<Option<&str>, _>("pricing_mode")? == Some("role_split")
                && row.try_get::<Option<&str>, _>("offer_currency")?
                    == Some(text(row, "currency")?)
                && row.try_get::<Option<i32>, _>("policy_version")? == Some(self.policy)
                && previous(row, "gross_amount")? == Some(r.budget.rate)
                && previous(row, "gross_total_amount")? == Some(r.budget.total)
                && previous(row, "regular_percent")? == Some(self.regular)
                && previous(row, "senior_percent")? == Some(self.senior)
                && previous(row, "platform_percent_override")? == r.percent
                && previous(row, "platform_share_fixed_total")? == r.fixed
                && previous(row, "platform_share_per_teaching_day")? == r.daily
                && previous(row, "platform_total_amount")? == Some(self.split.platform_total),
        )
    }
}
pub(in crate::invoice_repository) fn percent_split(budget: Budget, regular: i64) -> Result<Split> {
    let net = |n| lecturer_share(n, regular).map_err(|_| INVALID);
    let lecturer = Budget {
        rate: net(budget.rate)?,
        total: net(budget.total)?,
    };
    Ok(Split {
        lecturer,
        platform_total: budget.total - lecturer.total,
        platform_basis_points: (10_000 - regular).try_into().map_err(|_| INVALID)?,
    })
}
async fn terms(db: &mut PgConnection, r: &Request, row: &PgRow) -> Result<Terms> {
    let policy = row.try_get::<Option<i32>, _>("version")?.unwrap_or(1);
    let split = if let Some(fixed) = r.fixed {
        r.budget.fixed(fixed).map_err(|_| BAD)?
    } else if let Some(daily) = r.daily {
        let slots=bounded(crate::invoice_repository::projection_dao::pricing_policy_slots_bounded_by_job_id_details(&r.id).record_all::<(String,String)>(db).await?)?;
        daily_split(row, &slots, r.budget, daily)?.ok_or(BAD)?
    } else {
        let explicit = r.percent.map(|n| 10_000 - n);
        let regular = explicit
            .or(previous(row, "default_regular")?)
            .unwrap_or(5000);
        let senior = explicit
            .or(previous(row, "default_senior")?)
            .unwrap_or(5000);
        return Ok(Terms {
            policy,
            regular,
            senior,
            split: percent_split(r.budget, regular)?,
        });
    };
    let regular = 10_000 - i64::from(split.platform_basis_points);
    Ok(Terms {
        policy,
        regular,
        senior: regular,
        split,
    })
}

use super::edit_dao as dao;
pub use dao::commission_quote_signatures;

pub(super) async fn save(db: &mut PgConnection, mut r: Request) -> Result<Value> {
    let version = crate::invoice_repository::projection_dao::commission_job_for_id(&r.id)
        .scalar_optional::<i32>(&mut *db)
        .await?
        .ok_or(ReadError::Denied)?;
    let row = dao::editable(db, &r.id).await?;
    if !r.clear_daily && r.percent.is_none() && r.daily.is_none() && r.fixed.is_none() {
        r.daily = previous(&row, "platform_share_per_teaching_day")?;
        r.fixed = previous(&row, "platform_share_fixed_total")?;
    }
    let explicit = r.clear_daily || r.daily.is_some() || r.fixed.is_some() || r.percent.is_some();
    if row.try_get::<bool, _>("company_internal")?
        || (!explicit && !row.try_get::<bool, _>("gross")?)
        || (explicit && text(&row, "edition")? != "internal")
    {
        return Err(ReadError::Denied);
    }
    if text(&row, "rate_unit")? == "fixed_total" && r.budget.rate != r.budget.total {
        return Err(BAD);
    }
    let t = terms(db, &r, &row).await?;
    if t.unchanged(&r, &row)? {
        return Ok(Value::Null);
    }
    // Role-specific rates never belong on the public listing.
    super::resolved_split(db).await?;
    let changed = crate::invoice_repository::capacity_dao::revise(
        db,
        &r.id,
        version,
        version.checked_add(1).ok_or(INVALID)?,
        true,
    )
    .await?;
    if changed.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    let exists = row.try_get::<Option<&str>, _>("pricing_mode")?.is_some();
    // The locked commission_job and pricing_editable projections both
    // exclude imported training blocks. Bind this one checked quote only.
    if text(&row, "edition")? == "internal" {
        local_context!(&mut *db,
            "commission_job" => @identifier: &r.id,
            "commission_org" => text(&row, "organisation_id")?,
        )
        .await?;
    }
    let saved = dao::save_quote(
        db,
        &r,
        &t,
        text(&row, "organisation_id")?,
        text(&row, "currency")?,
        exists,
    )
    .await?;
    local_context!(&mut *db,
        "commission_job" => "",
        "commission_org" => "",
    )
    .await?;
    if !saved {
        return Err(ReadError::Conflict);
    }
    crate::invoice_repository::journal_dao::commission_audit(db, &r.id).await?;
    Ok(Value::Null)
}
