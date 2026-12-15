//! Keep role selection and all inputs in the same authenticated snapshot.
//! Companies only receive grouped totals. Small own or platform snapshots
//! can be reduced by the browser without exposing job or person IDs.
use super::{InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, earnings, records::cents};
use crate::dashboard::{Row as Input, project};
use sqlx::{Row, postgres::PgRow};

// A current membership selects company scope even before its first request.
// The reader always returns one row, including when the login is wrong.
const ACCESS: &str = "select r.authorized, exists(select from private.reader_grants where permission='finance.gross.read'),
 m.organisation_id::text, exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 from private.dashboard_reader r left join private.dashboard_memberships m on true limit 1";
pub(super) const PLATFORM: &str = "select job_currency,claim_currency,
 ledger_currency,ledger_total::text,revised_platform::text,ledger_platform::text from private.commission_base
 join unnest($2::text[]::uuid[],$3::integer[]) picked(k,price) on picked.k=claim_id
 left join private.commission_prices p on p.priced_claim=claim_id and p.version=picked.price
 where picked.price is null or p.version is not null limit $1";
// This projection is disjoint from commission_base and requires both
// gross and finance access for internal revenue. Prices belong to jobs, not
// sessions. Use the same first-claim order as the dated finance reports.
pub(super) const VERSIONS: &str = "select claim_id::text,version from private.forecast_versions_v2 where company_internal limit 50001";
pub(super) const INTERNAL: &str =
    "select job_id::text,f.claim_id::text,company_internal,currency,internal_amount::text,
 gross_total_amount::text,total_amount::text,revised_total
 from private.forecast_base_v2 f
 join unnest($2::text[]::uuid[],$3::integer[]) picked(id,rev) on picked.id=f.claim_id
 left join private.forecast_terms m on m.claim_id=f.claim_id and m.version=picked.rev
 where company_internal and (picked.rev is null or m.version is not null)
 limit $1";
const COMPANY: &str = "select organisation_id::text,organisation_name,currency,
 gross_total_amount::text,own_only,requested_total from private.dashboard_company_inputs
 order by organisation_name,currency,organisation_id limit $1";

impl InvoiceRepository {
    pub async fn summary(&self, session: InvoiceSession) -> Result<Vec<u8>, ReadError> {
        self.dashboard_summary(session, false).await
    }
    pub async fn dashboard_summary(
        &self,
        session: InvoiceSession,
        browser_inputs: bool,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(&session, false, "/rpc/dashboard_financial_summary")
            .await?;
        let (authorized, gross, membership, lecturer): (bool, bool, Option<String>, bool) =
            sqlx::query_as(ACCESS).fetch_one(&mut *tx).await?;
        if !authorized {
            return Err(ReadError::Denied);
        }
        let sql = if gross {
            PLATFORM
        } else if membership.is_some() {
            COMPANY
        } else if lecturer {
            return earnings::read(
                tx,
                Some(session.actor.to_string()),
                None,
                earnings::Output::Dashboard {
                    inputs: browser_inputs,
                },
            )
            .await;
        } else {
            tx.commit().await?;
            return Ok(b"[]".to_vec());
        };
        let query = sqlx::query(sql).bind(MAX_PAYMENTS as i64 + 1);
        let rows = if gross {
            let selected =
                super::commission::select_versions(&mut tx, None, None, MAX_PAYMENTS).await?;
            let result = query
                .bind(&selected.ids)
                .bind(selected.prices)
                .fetch_all(&mut *tx)
                .await?;
            if result.len() != selected.ids.len() {
                return Err(ReadError::Invalid);
            }
            result
        } else {
            query.fetch_all(&mut *tx).await?
        };
        if rows.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let internal = if gross {
            let remaining = MAX_PAYMENTS - rows.len();
            let versions =
                super::amendments::reduce(&mut tx, sqlx::query(VERSIONS), MAX_PAYMENTS).await?;
            if versions.len() > remaining {
                return Err(ReadError::TooLarge);
            }
            let (keys, numbers): (Vec<_>, Vec<_>) = versions.into_iter().unzip();
            let internal = sqlx::query(INTERNAL)
                .bind(remaining as i64 + 1)
                .bind(&keys)
                .bind(numbers)
                .fetch_all(&mut *tx)
                .await?;
            if internal.len() > remaining {
                return Err(ReadError::TooLarge);
            }
            if internal.len() != keys.len() {
                return Err(ReadError::Invalid);
            }
            internal
        } else {
            vec![]
        };
        super::revenue::validate_claims(&internal)?;
        let anchors = super::revenue::Anchors::load(&mut tx, &internal).await?;
        tx.commit().await?;
        tokio::task::spawn_blocking(move || {
            let mut inputs = Vec::with_capacity(rows.len() + internal.len());
            for row in rows {
                if gross {
                    inputs.push(platform(row)?)
                } else if let Some(input) = company(row)? {
                    inputs.push(input)
                }
            }
            for row in &internal {
                let mut price = row.try_get::<Option<&str>, _>("gross_total_amount")?;
                if price.is_none() {
                    price = super::revenue::internal_revenue(
                        anchors.owns(row.try_get("job_id")?, row.try_get("claim_id")?),
                        row.try_get("internal_amount")?,
                    );
                }
                let Some(price) = price else { continue };
                let total = cents(price)?;
                let fee = cents(
                    row.try_get::<Option<&str>, _>("revised_total")?
                        .unwrap_or(row.try_get("total_amount")?),
                )?;
                let margin = total.checked_sub(fee).ok_or(ReadError::Invalid)?;
                inputs.push(
                    Input::platform(row.try_get("currency")?, margin, total)
                        .map_err(|_| ReadError::Invalid)?,
                );
            }
            project(inputs, browser_inputs, gross).map_err(|_| ReadError::Invalid)
        })
        .await
        .map_err(|_| ReadError::Unavailable)?
    }
}
fn platform(row: PgRow) -> Result<Input, ReadError> {
    let text = |key: &str| row.try_get::<Option<&str>, _>(key);
    let currency = text("ledger_currency")?
        .or(text("claim_currency")?)
        .or(text("job_currency")?)
        .ok_or(ReadError::Invalid)?;
    let gross = text("ledger_total")?;
    let platform = text("revised_platform")?.or(text("ledger_platform")?);
    let (amount, total) = match (platform, gross) {
        (Some(fee), Some(price)) => (cents(fee)?, cents(price)?),
        _ => (0, 0),
    };
    Input::platform(currency.into(), amount, total).map_err(|_| ReadError::Invalid)
}
fn company(row: PgRow) -> Result<Option<Input>, ReadError> {
    if row.try_get::<bool, _>("own_only")?
        && row
            .try_get::<Option<&str>, _>("requested_total")?
            .map(cents)
            .transpose()?
            .unwrap_or(0)
            == 0
    {
        return Ok(None);
    }
    let amount = row
        .try_get::<Option<&str>, _>("gross_total_amount")?
        .map(cents)
        .transpose()?
        .unwrap_or(0);
    Input::client(
        row.try_get("currency")?,
        amount,
        row.try_get("organisation_id")?,
        row.try_get("organisation_name")?,
    )
    .map(Some)
    .map_err(|_| ReadError::Invalid)
}
