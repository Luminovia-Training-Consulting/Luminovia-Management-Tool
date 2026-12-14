//! Changes to an unaccepted offer. Lock the job before resolving inherited
//! shares and never accept calculated lecturer amounts from a browser.
use super::{
    BAD, DAILY, FIXED, INVALID, LIMIT, PERCENT, ReadError, Result, arguments, bounded, cents,
    components::round, parse_uuid_bytes, text,
};
use crate::{
    invoice_repository::commission::daily_split,
    platform_split::{Budget, Split},
};
use serde_json::Value;
use sqlx::{PgConnection, Row, postgres::PgRow};

pub(super) struct Request {
    pub path: &'static str,
    id: String,
    budget: Budget,
    percent: Option<i64>,
    daily: Option<i64>,
    fixed: Option<i64>,
}
fn scaled(v: &Value, max: i64) -> Option<i64> {
    let n = crate::dashboard::cents(v.as_number()?).ok()?;
    (0..=max).contains(&n).then_some(n)
}
const MAX: i64 = 999_999_999_999;
impl Request {
    pub fn parse(path: &str, body: &[u8]) -> Option<Self> {
        let raw: Value = arguments(body)?;
        let (route, field) = match path {
            PERCENT => ("/rpc/set_job_commission", "p_platform_percent"),
            DAILY => (
                "/rpc/set_job_commission_daily",
                "p_platform_share_per_teaching_day",
            ),
            FIXED => (
                "/rpc/set_job_commission_fixed_total",
                "p_platform_share_fixed_total",
            ),
            _ => return None,
        };
        if raw.as_object()?.keys().any(|k| {
            k != field
                && !matches!(
                    k.as_str(),
                    "p_job_id" | "p_gross_amount" | "p_gross_total_amount"
                )
        }) {
            return None;
        }
        let id = raw["p_job_id"].as_str()?.to_owned();
        parse_uuid_bytes(&id).ok()?;
        let budget = Budget {
            rate: scaled(&raw["p_gross_amount"], MAX)?,
            total: scaled(&raw["p_gross_total_amount"], MAX)?,
        };
        if budget.rate == 0 || budget.total == 0 {
            return None;
        }
        let mut r = Self {
            path: route,
            id,
            budget,
            percent: None,
            daily: None,
            fixed: None,
        };
        match path {
            DAILY => r.daily = Some(scaled(&raw[field], MAX)?),
            FIXED => r.fixed = Some(scaled(&raw[field], budget.total)?),
            PERCENT if !raw[field].is_null() => r.percent = Some(scaled(&raw[field], 10_000)?),
            _ => {}
        }
        Some(r)
    }
}
fn previous(row: &PgRow, key: &str) -> Result<Option<i64>> {
    row.try_get::<Option<&str>, _>(key)?.map(cents).transpose()
}
fn decimal(n: i64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}
struct Terms {
    regular: i64,
    senior: i64,
    policy: i32,
    split: Split,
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
    let net = |n: i64| round(i128::from(n) * i128::from(regular), 10_000) as i64;
    let lecturer = Budget {
        rate: net(budget.rate),
        total: net(budget.total),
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
        let slots=bounded(sqlx::query_as::<_,(String,String)>("select starts_at::text,ends_at::text from private.pricing_policy_slots where job_id=$1::text::uuid limit $2")
            .bind(&r.id).bind(LIMIT).fetch_all(db).await?)?;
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

const INSERT:&str="insert into private.commission_quote(job_id,organisation_id,gross_amount,gross_total_amount,
 platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,
 regular_percent,senior_percent,policy_version,platform_percent_override,platform_share_per_teaching_day,platform_share_fixed_total,updated_at)
 values($1::text::uuid,$2::text::uuid,$3::text::numeric,$4::text::numeric,$5::text::numeric,$6::text::numeric,
 $7::text::numeric,$8::text::numeric,$9,'role_split',$10::text::numeric,$11::text::numeric,$12,$13::text::numeric,
 $14::text::numeric,$15::text::numeric,$16::text::timestamptz)";
const UPDATE:&str="update private.commission_quote set organisation_id=$2::text::uuid,gross_amount=$3::text::numeric,
 gross_total_amount=$4::text::numeric,platform_percent=$5::text::numeric,platform_total_amount=$6::text::numeric,
 lecturer_net_amount=$7::text::numeric,lecturer_net_total_amount=$8::text::numeric,currency=$9,pricing_mode='role_split',
 regular_percent=$10::text::numeric,senior_percent=$11::text::numeric,policy_version=$12,platform_percent_override=$13::text::numeric,
 platform_share_per_teaching_day=$14::text::numeric,platform_share_fixed_total=$15::text::numeric,updated_at=$16::text::timestamptz
 where job_id=$1::text::uuid";

pub(super) async fn save(db: &mut PgConnection, mut r: Request) -> Result<Value> {
    let version = sqlx::query_scalar::<_, i32>(
        "select terms_version from private.commission_job where id=$1::text::uuid for update",
    )
    .bind(&r.id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ReadError::Denied)?;
    let row=sqlx::query("select e.organisation_id::text,e.currency,e.version,e.gross,e.edition,p.rate_unit,p.time_zone,
        p.currency as offer_currency,p.pricing_mode,p.policy_version,p.gross_amount::text,p.gross_total_amount::text,
        p.platform_share_per_teaching_day::text,p.platform_share_fixed_total::text,p.platform_percent_override::text,
        p.platform_total_amount::text,p.regular_percent::text,p.senior_percent::text,
        d.regular_percent::text as default_regular,d.senior_percent::text as default_senior
        from private.pricing_editable e join private.pricing_visible_policy p on p.id=e.id left join private.pricing_policy d on true where e.id=$1::text::uuid")
        .bind(&r.id).fetch_one(&mut *db).await?;
    if r.percent.is_none() && r.daily.is_none() && r.fixed.is_none() {
        r.daily = previous(&row, "platform_share_per_teaching_day")?;
        r.fixed = previous(&row, "platform_share_fixed_total")?;
    }
    let explicit = r.daily.is_some() || r.fixed.is_some() || r.percent.is_some();
    if (!explicit && !row.try_get::<bool, _>("gross")?)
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
    // Clear the public quote first so the existing compatibility trigger
    // sees zero amounts and cannot increment the terms version a second time.
    let changed=sqlx::query("update private.commission_job set amount=0,total_amount=0,terms_version=$2 where id=$1::text::uuid and terms_version=$3")
        .bind(&r.id).bind(version.checked_add(1).ok_or(INVALID)?).bind(version).execute(&mut *db).await?;
    if changed.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    let exists = row.try_get::<Option<&str>, _>("pricing_mode")?.is_some();
    let result = sqlx::query(if exists { UPDATE } else { INSERT })
        .bind(&r.id)
        .bind(text(&row, "organisation_id")?)
        .bind(decimal(r.budget.rate))
        .bind(decimal(r.budget.total))
        .bind(decimal(t.split.platform_basis_points.into()))
        .bind(decimal(t.split.platform_total))
        .bind(decimal(t.split.lecturer.rate))
        .bind(decimal(t.split.lecturer.total))
        .bind(text(&row, "currency")?)
        .bind(decimal(t.regular))
        .bind(decimal(t.senior))
        .bind(t.policy)
        .bind(r.percent.map(decimal))
        .bind(r.daily.map(decimal))
        .bind(r.fixed.map(decimal))
        .bind(jiff::Timestamp::now().to_string())
        .execute(&mut *db)
        .await?;
    if result.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    sqlx::query("insert into private.commission_audit(actor_id,action,resource_id,details) values(auth.uid(),'job.commission_configured',$1::text::uuid,'{}'::jsonb)")
        .bind(&r.id).execute(db).await?;
    Ok(Value::Null)
}
