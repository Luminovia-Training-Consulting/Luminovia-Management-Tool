//! Versioned compensation policy. Existing contracts, priced offers and
//! snapshots must not be revalued when administration changes defaults.
use super::{
    BAD, INVALID, LIMIT, ReadError, Result, bounded, cents, edit::percent_split, policy, text,
};
use crate::platform_split::Budget;
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Defaults {
    p_regular_percent: Number,
    p_senior_percent: Number,
    p_expected_version: i32,
}

fn scaled(n: i64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}
pub(super) async fn save(db: &mut PgConnection, value: Defaults) -> Result<Value> {
    let regular = crate::dashboard::cents(&value.p_regular_percent).map_err(|_| BAD)?;
    let senior = crate::dashboard::cents(&value.p_senior_percent).map_err(|_| BAD)?;
    if regular < 0 || regular >= senior || senior > 10_000 {
        return Err(BAD);
    }
    let existing = sqlx::query_scalar::<_, i32>(
        "select version from private.price_defaults where singleton for update",
    )
    .fetch_optional(&mut *db)
    .await?;
    if existing.unwrap_or(0) != value.p_expected_version {
        return Err(ReadError::Conflict);
    }
    let version = value.p_expected_version.checked_add(1).ok_or(INVALID)?;
    let now = jiff::Timestamp::now().to_string();
    let statement = if existing.is_some() {
        "update private.price_defaults set regular_percent=$1::text::numeric,senior_percent=$2::text::numeric,
            version=$3,updated_at=$4::text::timestamptz,updated_by=auth.uid() where singleton"
    } else {
        "insert into private.price_defaults(regular_percent,senior_percent,version,updated_at,updated_by,singleton)
            values($1::text::numeric,$2::text::numeric,$3,$4::text::timestamptz,auth.uid(),true)"
    };
    let written = sqlx::query(statement)
        .bind(scaled(regular))
        .bind(scaled(senior))
        .bind(version)
        .bind(&now)
        .execute(&mut *db)
        .await?;
    if written.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }

    let rows = bounded(
        sqlx::query(
            "select o.job_id::text,o.gross_amount::text,o.gross_total_amount::text,j.terms_version
        from private.price_unclaimed_jobs j join private.price_unclaimed_offers o on j.id=o.job_id
        where o.policy_version is null order by j.id limit $1 for update of j,o",
        )
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?;
    let mut ids = Vec::<String>::new();
    let mut rates = Vec::new();
    let mut totals = Vec::new();
    let mut margins = Vec::new();
    let mut revisions = Vec::new();
    for row in rows {
        let budget = Budget {
            rate: cents(text(&row, "gross_amount")?)?,
            total: cents(text(&row, "gross_total_amount")?)?,
        };
        let split = percent_split(budget, regular)?;
        ids.push(row.try_get("job_id")?);
        rates.push(scaled(split.lecturer.rate));
        totals.push(scaled(split.lecturer.total));
        margins.push(scaled(split.platform_total));
        revisions.push(
            row.try_get::<i32, _>("terms_version")?
                .checked_add(1)
                .ok_or(INVALID)?,
        );
    }
    if !ids.is_empty() {
        super::resolved_split(db).await?;
        let offers=sqlx::query("update private.price_unclaimed_offers o set regular_percent=$5::text::numeric,
            senior_percent=$6::text::numeric,policy_version=$7,platform_percent=$8::text::numeric,
            lecturer_net_amount=x.rate::numeric,lecturer_net_total_amount=x.total::numeric,platform_total_amount=x.margin::numeric
            from unnest($1::text[],$2::text[],$3::text[],$4::text[]) x(id,rate,total,margin)
            where o.job_id=x.id::uuid and o.policy_version is null")
            .bind(&ids).bind(rates).bind(totals).bind(margins).bind(scaled(regular)).bind(scaled(senior)).bind(version)
            .bind(scaled(10_000-regular)).execute(&mut *db).await?;
        let jobs = sqlx::query(
            "update private.price_unclaimed_jobs j set terms_version=x.revision
            from unnest($1::text[],$2::integer[]) x(id,revision) where j.id=x.id::uuid",
        )
        .bind(&ids)
        .bind(revisions)
        .execute(&mut *db)
        .await?;
        if offers.rows_affected() != ids.len() as u64 || jobs.rows_affected() != ids.len() as u64 {
            return Err(ReadError::Conflict);
        }
    }
    sqlx::query("insert into private.price_audit(actor_id,action,details) values(auth.uid(),'compensation.policy_changed',$1::text::jsonb)")
        .bind(json!({"version":version}).to_string()).execute(&mut *db).await?;
    policy::access(db).await
}
