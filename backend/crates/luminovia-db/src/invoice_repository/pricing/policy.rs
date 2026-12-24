//! Role defaults, individual exceptions and negotiated platform shares.
use super::{BAD, ReadError, Result, audit, bounded, cents, money, text};
use crate::invoice_repository::commission::daily;
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

use super::policy_dao as dao;
fn optional(row: &PgRow, key: &str) -> Result<Option<Value>> {
    row.try_get::<Option<&str>, _>(key)?
        .map(|s| money(cents(s)?.into()))
        .transpose()
}
pub(super) async fn access(db: &mut PgConnection) -> Result<Value> {
    let a = dao::access(db).await?;
    let gross: bool = a.try_get("gross")?;
    let accounts = gross
        || (text(&a, "edition")? == "internal"
            && a.try_get::<bool, _>("roles")?
            && a.try_get::<bool, _>("organisations")?);
    let mut out = json!({"can_manage_gross":gross,"can_manage_client_memberships":accounts,
        "can_request":gross || a.try_get::<bool,_>("member")?,"policy_configured":a.try_get::<bool,_>("configured")?});
    if gross {
        out["regular_lecturer_percent"] = optional(&a, "regular_percent")?.unwrap_or(Value::Null);
        out["senior_lecturer_percent"] = optional(&a, "senior_percent")?.unwrap_or(Value::Null);
        out["policy_version"] = json!(a.try_get::<Option<i32>, _>("version")?.unwrap_or(0));
    } else if a.try_get::<bool, _>("price_own")? {
        out["can_manage_own_course_pricing"] = Value::Bool(true);
    }
    Ok(out)
}

pub(super) async fn offer(db: &mut PgConnection, id: &str) -> Result<Value> {
    let row = dao::offer(db, id).await?;
    let Some(row) = row else {
        return Err(ReadError::Denied);
    };
    if row.try_get::<Option<&str>, _>("visible_id")?.is_none() {
        return if row.try_get::<bool, _>("admin_allowed")? {
            Ok(Value::Null)
        } else {
            Err(ReadError::Denied)
        };
    }
    if row.try_get::<Option<&str>, _>("pricing_mode")? != Some("role_split") {
        return Ok(Value::Null);
    }
    let Some(version) = row.try_get::<Option<i32>, _>("policy_version")? else {
        return Ok(Value::Null);
    };
    let mut out = json!({"regular_lecturer_percent":optional(&row,"regular_percent")?,
        "senior_lecturer_percent":optional(&row,"senior_percent")?,"policy_version":version});
    if let Some(percent) = optional(&row, "platform_percent_override")? {
        out["platform_percent_override"] = percent;
    }
    if let Some(rate) = optional(&row, "daily")? {
        out["platform_share_per_teaching_day"] = rate;
        let slots = bounded(
            crate::invoice_repository::projection_dao::pricing_policy_slots_bounded_by_job_id(id)
                .record_all::<(String, String)>(db)
                .await?,
        )?;
        out["platform_total_amount"] = if row.try_get::<bool, _>("company_internal")? {
            Value::Null
        } else {
            daily(&row, &slots)?
                .map(|s| money(s.platform_total.into()))
                .transpose()?
                .unwrap_or(Value::Null)
        };
    }
    if let Some(total) = optional(&row, "platform_share_fixed_total")? {
        out["platform_total_amount"] = total.clone();
        out["platform_share_fixed_total"] = total;
    }
    if !row.try_get::<bool, _>("gross")? {
        out["gross_amount"] = money(cents(text(&row, "offer_rate")?)?.into())?;
        out["gross_total_amount"] = money(cents(text(&row, "offer_total")?)?.into())?;
    }
    Ok(out)
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveLecturerCompensationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Payment {
    pub p_user_id: String,
    p_expected_version: i32,
    pub(super) p_mode: String,
    pub(super) p_percent: Number,
    pub(super) p_daily_rate: Number,
    pub(super) p_currency: String,
}

async fn store(db: &mut PgConnection, p: &Payment, version: i32, custom: bool) -> Result<Value> {
    if version != p.p_expected_version {
        return Err(ReadError::Conflict);
    }
    if !(1..1999).contains(&version)
        || !matches!(p.p_mode.as_str(), "daily" | "percent")
        || !matches!(p.p_currency.as_str(), "EUR" | "AUD" | "USD" | "CHF")
        || !(0..=10_000)
            .contains(&luminovia_domain::dashboard::cents(&p.p_percent).map_err(|_| BAD)?)
        || !(0..=99_999_999_999_999)
            .contains(&luminovia_domain::dashboard::cents(&p.p_daily_rate).map_err(|_| BAD)?)
    {
        return Err(BAD);
    }
    let next = version.checked_add(1).ok_or(super::INVALID)?;
    if dao::store(db, p, version, next, custom).await? != 1 {
        return Err(ReadError::Conflict);
    }
    audit(
        db,
        "lecturer.compensation_changed",
        &p.p_user_id,
        json!({"version":next,"mode":p.p_mode}),
    )
    .await?;
    Ok(
        json!({"mode":p.p_mode,"percent":p.p_percent,"daily_rate":p.p_daily_rate,"currency":p.p_currency,"version":next,"is_customized":true}),
    )
}

pub(super) async fn teacher(
    db: &mut PgConnection,
    id: &str,
    change: Option<&Payment>,
) -> Result<Value> {
    let t = dao::teacher(db, id).await?.ok_or(BAD)?;
    let version = t.try_get::<Option<i32>, _>("version")?;
    if let Some(p) = change {
        return store(db, p, version.unwrap_or(1), version.is_some()).await;
    }
    if let Some(version) = version {
        return Ok(
            json!({"mode":text(&t,"mode")?,"percent":money(cents(text(&t,"percent")?)?.into())?,
            "daily_rate":money(cents(text(&t,"daily_rate")?)?.into())?,"currency":text(&t,"currency")?,
            "version":version,"is_customized":true}),
        );
    }
    let key = if t.try_get::<bool, _>("senior")? {
        "senior_percent"
    } else {
        "regular_percent"
    };
    Ok(
        json!({"mode":"percent","percent":optional(&t,key)?.unwrap_or(json!(50)),
        "daily_rate":200,"currency":"EUR","version":1,"is_customized":false}),
    )
}
