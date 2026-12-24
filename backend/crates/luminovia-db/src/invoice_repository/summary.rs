//! Keep role selection and all inputs in the same authenticated snapshot.
//! Companies only receive grouped totals. Small own or platform snapshots
//! can be reduced by the browser without exposing job or person IDs.
use super::{InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, earnings, records::cents};
use luminovia_domain::dashboard::{Row as Input, project};
use sqlx::{Row, postgres::PgRow};

use super::forecast::dao;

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
            dao::dashboard_actor(&mut tx).await?;
        if !authorized {
            return Err(ReadError::Denied);
        }
        let rows = if gross {
            let selected =
                super::commission::select_versions(&mut tx, None, None, MAX_PAYMENTS).await?;
            dao::rows(
                &mut tx,
                dao::Projection::Platform,
                selected.ids,
                selected.prices,
                MAX_PAYMENTS,
            )
            .await?
        } else if membership.is_some() {
            dao::company(&mut tx).await?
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
        if rows.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let internal = if gross {
            let remaining = MAX_PAYMENTS - rows.len();
            let versions = dao::versions(&mut tx, dao::Scope::Internal).await?;
            if versions.len() > remaining {
                return Err(ReadError::TooLarge);
            }
            let (keys, numbers): (Vec<_>, Vec<_>) = versions.into_iter().unzip();
            dao::rows(&mut tx, dao::Projection::Internal, keys, numbers, remaining).await?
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
                    row.try_get::<Option<&str>, _>("internal_fee")?
                        .unwrap_or("0"),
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
