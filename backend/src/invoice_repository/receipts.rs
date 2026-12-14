//! Invoice notification fan-out is atomic with the originating change. Also
//! works on a mixed deployment where legacy writers may have issued a receipt.
use super::{
    ReadError,
    period::{bounded, utc},
};
use jiff::Timestamp;
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;
pub(super) async fn review(db: &mut PgConnection, id: &str, reopened: bool) -> Result<()> {
    managers(db, id, "invoice_review_requested", true, reopened).await
}
async fn managers(
    db: &mut PgConnection,
    id: &str,
    kind: &str,
    self_allowed: bool,
    reopen: bool,
) -> Result<()> {
    let users = bounded(
        sqlx::query_scalar::<_, String>(
            "select id::text from private.receipt_managers
        where $1 or id<>auth.uid() order by id limit 50001",
        )
        .bind(self_allowed)
        .fetch_all(&mut *db)
        .await?,
    )?;
    if users.is_empty() {
        return Ok(());
    }
    if reopen {
        sqlx::query(
            "update private.receipt_to_manager set read_at=null,created_at=$3::text::timestamptz
            where resource_id=$1::text::uuid and kind=$2 and user_id=any($4::text[]::uuid[])",
        )
        .bind(id)
        .bind(kind)
        .bind(utc(Timestamp::now()))
        .bind(&users)
        .execute(&mut *db)
        .await?;
    }
    crate::invoice_repository::notification_create::Notice::Managers {
        kind,
        people: &users,
    }
    .insert(db, id)
    .await?;
    Ok(())
}
pub(super) async fn decision(
    db: &mut PgConnection,
    action: &str,
    id: &str,
    details: &serde_json::Value,
) -> Result<()> {
    let kind = match action {
        "invoice.series_correction_acknowledged" => {
            return managers(db, id, "invoice_correction_acknowledged", false, false).await;
        }
        "invoice.series_correction_disputed" => {
            return managers(db, id, "invoice_correction_disputed", false, false).await;
        }
        "invoice.exception_approved" => "invoice_exception_available",
        "invoice.exception_revoked" => "invoice_exception_revoked",
        "invoice.series_approved" => "invoice_series_available",
        "invoice.series_revoked" => "invoice_series_revoked",
        "invoice.series_correction_proposed" => "invoice_correction_proposed",
        "invoice.series_correction_withdrawn" => "invoice_correction_withdrawn",
        "invoice.series_repayment_recorded" => "invoice_correction_repayment_recorded",
        "invoice.series_repayment_voided" => "invoice_correction_repayment_voided",
        _ => return Err(ReadError::Invalid),
    };
    let claim = if let Some(claim) = details["claim_id"].as_str() {
        claim.to_owned()
    } else {
        sqlx::query_scalar::<_, String>(
            "select claim_id::text from private.series_write_correction where id=$1::text::uuid",
        )
        .bind(
            details["correction_id"]
                .as_str()
                .ok_or(ReadError::Invalid)?,
        )
        .fetch_one(&mut *db)
        .await?
    };
    crate::invoice_repository::notification_create::Notice::Teacher {
        kind,
        claim: &claim,
    }
    .insert(db, id)
    .await?;
    Ok(())
}
