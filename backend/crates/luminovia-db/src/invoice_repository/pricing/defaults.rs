//! Versioned compensation policy. Existing contracts, priced offers and
//! snapshots must not be revalued when administration changes defaults.
use super::{BAD, INVALID, ReadError, Result, cents, edit::percent_split, policy, text};
use luminovia_domain::platform_split::Budget;
use serde::Deserialize;
use serde_json::{Number, Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ConfigureCompensationPolicyInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Defaults {
    p_regular_percent: Number,
    p_senior_percent: Number,
    p_expected_version: i32,
}

use super::defaults_dao as dao;
fn scaled(n: i64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}
pub(super) async fn save(db: &mut PgConnection, value: Defaults) -> Result<Value> {
    let regular = luminovia_domain::dashboard::cents(&value.p_regular_percent).map_err(|_| BAD)?;
    let senior = luminovia_domain::dashboard::cents(&value.p_senior_percent).map_err(|_| BAD)?;
    if regular < 0 || regular >= senior || senior > 10_000 {
        return Err(BAD);
    }
    let existing = dao::version(db).await?;
    if existing.unwrap_or(0) != value.p_expected_version {
        return Err(ReadError::Conflict);
    }
    let version = value.p_expected_version.checked_add(1).ok_or(INVALID)?;
    let policy = dao::Policy {
        regular: scaled(regular),
        senior: scaled(senior),
        version,
        platform: scaled(10_000 - regular),
    };
    if policy.write(db, existing.is_some()).await? != 1 {
        return Err(ReadError::Conflict);
    }
    let rows = dao::unclaimed(db).await?;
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
        let offers = policy.offers(db, &ids, rates, totals, margins).await?;
        let jobs =
            crate::invoice_repository::capacity_dao::update_many(db, None, &ids, revisions).await?;
        if offers != ids.len() as u64 || jobs.rows_affected() != ids.len() as u64 {
            return Err(ReadError::Conflict);
        }
    }
    crate::invoice_repository::journal_dao::price_audit_compensation_policy_changed(
        &mut *db,
        &(json!({"version":version}).to_string()),
    )
    .await?;
    policy::access(db).await
}
