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
const PLATFORM: &str = "select claim_id::text,job_currency,claim_currency,offer_currency,
 ledger_currency,ledger_total::text,offer_total::text,revised_platform::text,
 ledger_platform::text,offer_platform::text from private.commission_claim_inputs limit $1";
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
        let rows = sqlx::query(sql)
            .bind(MAX_PAYMENTS as i64 + 1)
            .fetch_all(&mut *tx)
            .await?;
        if rows.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || {
            let mut inputs = Vec::with_capacity(rows.len());
            for row in rows {
                if gross {
                    inputs.push(platform(row)?)
                } else if let Some(input) = company(row)? {
                    inputs.push(input)
                }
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
        .or(text("offer_currency")?)
        .or(text("claim_currency")?)
        .or(text("job_currency")?)
        .ok_or(ReadError::Invalid)?;
    let gross = text("ledger_total")?.or(text("offer_total")?);
    let platform = text("revised_platform")?
        .or(text("ledger_platform")?)
        .or(text("offer_platform")?);
    let (amount, total) = match (text("claim_id")?, platform, gross) {
        (Some(_), Some(fee), Some(price)) => (cents(fee)?, cents(price)?),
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
