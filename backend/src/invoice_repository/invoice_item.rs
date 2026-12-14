//! Authority for a live lecturer invoice line. Submissions bind the locked,
//! lecturer-owned claim/approval. Reviews read only the same invoice's
//! matching, unrevoked approval under the finance role. Neither path accepts
//! approval terms, prices or an interim flag supplied by a caller.
use super::ReadError;

type Result<T> = std::result::Result<T, ReadError>;
const STALE: ReadError = ReadError::Conflict;
const BAD: ReadError = ReadError::BadRequest;

pub(super) enum Authority {
    Ordinary {
        confirmed: bool,
        reserved: bool,
    },
    Exception {
        amount: i128,
        currency: String,
        due: String,
        reserved: bool,
    },
    Series {
        kind: String,
        gross: i128,
        credited: i128,
        currency: String,
        due: String,
    },
}

pub(super) enum Activation {
    Insert,
    // The review command writes only 'active'. It always validates the
    // immutable kind read from the original row under the invoice lock.
    Review { was_active: bool },
}

impl Authority {
    pub(super) fn validate(
        &self,
        action: Activation,
        interim: bool,
        amount: i128,
        currency: &str,
        due: &str,
    ) -> Result<()> {
        if !matches!(self, Self::Series { .. }) && interim {
            return Err(BAD);
        }
        let (approved, expected_currency, expected_due) = match self {
            Self::Ordinary { reserved: true, .. } | Self::Exception { reserved: true, .. } => {
                return Err(STALE);
            }
            Self::Ordinary { confirmed, .. } => {
                return if *confirmed { Ok(()) } else { Err(BAD) };
            }
            Self::Exception {
                amount,
                currency,
                due,
                ..
            } => (*amount, currency, due),
            Self::Series {
                kind,
                gross,
                credited,
                currency,
                due,
            } => {
                if matches!(action, Activation::Review { was_active: false })
                    || (kind == "interim") != interim
                    || !matches!(kind.as_str(), "interim" | "final")
                    || credited > gross
                {
                    return Err(STALE);
                }
                (
                    gross.checked_sub(*credited).ok_or(ReadError::Invalid)?,
                    currency,
                    due,
                )
            }
        };
        if amount != approved
            || currency != expected_currency.as_str()
            || due != expected_due.as_str()
        {
            return Err(STALE);
        }
        Ok(())
    }
}

/// Bind only the invoice validated by this transaction. The installer
/// additionally restricts the writer role, isolation and exact statements.
pub(super) async fn authorise(db: &mut sqlx::PgConnection, invoice: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.authorised_invoice',$1,true)")
        .bind(invoice)
        .execute(db)
        .await?;
    Ok(())
}
