//! Role defaults, individual exceptions and negotiated platform shares.
use super::{BAD, LIMIT, ReadError, Result, audit, bounded, cents, money, text};
use crate::invoice_repository::commission::daily;
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

fn optional(row: &PgRow, key: &str) -> Result<Option<Value>> {
    row.try_get::<Option<&str>, _>(key)?
        .map(|s| money(cents(s)?.into()))
        .transpose()
}
pub(super) async fn access(db: &mut PgConnection) -> Result<Value> {
    let a=sqlx::query("select c.edition,c.gross,c.configured,c.member,c.roles,c.organisations,c.price_own,
        p.regular_percent::text,p.senior_percent::text,p.version from private.pricing_capabilities c left join private.pricing_policy p on true")
        .fetch_one(db).await?;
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
    let row=sqlx::query("select gross,pricing_mode,policy_version,regular_percent::text,senior_percent::text,platform_percent_override::text,
        platform_share_fixed_total::text,platform_share_per_teaching_day::text as daily,gross_amount::text as offer_rate,
        gross_total_amount::text as offer_total,company_internal,time_zone,rate_unit,
        v.id::text visible_id,a.allowed admin_allowed
        from private.pricing_admin a left join private.pricing_visible_policy v on v.id=$1::text::uuid")
        .bind(id).fetch_optional(&mut *db).await?;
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
        let slots=bounded(sqlx::query_as::<_,(String,String)>("select starts_at::text,ends_at::text from private.pricing_policy_slots where job_id=$1::text::uuid limit $2")
            .bind(id).bind(LIMIT).fetch_all(db).await?)?;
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
#[serde(deny_unknown_fields)]
pub(super) struct Payment {
    pub p_user_id: String,
    p_expected_version: i32,
    p_mode: String,
    p_percent: Number,
    p_daily_rate: Number,
    p_currency: String,
}

async fn store(db: &mut PgConnection, p: &Payment, version: i32, custom: bool) -> Result<Value> {
    if version != p.p_expected_version {
        return Err(ReadError::Conflict);
    }
    if !(1..1999).contains(&version)
        || !matches!(p.p_mode.as_str(), "daily" | "percent")
        || !matches!(p.p_currency.as_str(), "EUR" | "AUD" | "USD" | "CHF")
        || !(0..=10_000).contains(&crate::dashboard::cents(&p.p_percent).map_err(|_| BAD)?)
        || !(0..=99_999_999_999_999)
            .contains(&crate::dashboard::cents(&p.p_daily_rate).map_err(|_| BAD)?)
    {
        return Err(BAD);
    }
    let next = version.checked_add(1).ok_or(super::INVALID)?;
    let sql = if custom {
        "update private.price_teacher set mode=$2,percent=$3::text::numeric,daily_rate=$4::text::numeric,currency=$5,version=$6,
         updated_by=auth.uid(),updated_at=$7::text::timestamptz where user_id=$1::text::uuid and version=$8"
    } else {
        "insert into private.price_teacher(user_id,mode,percent,daily_rate,currency,version,updated_by)
         values($1::text::uuid,$2,$3::text::numeric,$4::text::numeric,$5,$6,auth.uid())"
    };
    let mut statement = sqlx::query(sql)
        .bind(&p.p_user_id)
        .bind(&p.p_mode)
        .bind(p.p_percent.to_string())
        .bind(p.p_daily_rate.to_string())
        .bind(&p.p_currency)
        .bind(next);
    if custom {
        statement = statement
            .bind(jiff::Timestamp::now().to_string())
            .bind(version);
    }
    if statement.execute(&mut *db).await?.rows_affected() != 1 {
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
    let t=sqlx::query("select t.mode,t.version,t.currency,t.daily_rate::text,t.percent::text,t.senior,p.senior_percent::text,p.regular_percent::text
        from private.pricing_teachers t left join private.pricing_policy p on true where t.id=$1::text::uuid")
        .bind(id).fetch_optional(&mut *db).await?.ok_or(BAD)?;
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
