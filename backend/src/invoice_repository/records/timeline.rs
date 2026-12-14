//! Reversals remain visible here even though receipt totals exclude them.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, cents, instant, money,
    parse_uuid_bytes,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaymentRequest {
    p_invoice_id: String,
}
impl PaymentRequest {
    pub fn parse(body: &[u8]) -> Option<Self> {
        if body.iter().copied().find(|c| !c.is_ascii_whitespace()) != Some(b'{') {
            return None;
        }
        let request: Self = serde_json::from_slice(body).ok()?;
        parse_uuid_bytes(&request.p_invoice_id).ok()?;
        Some(request)
    }
}

const OWNER: &str = "select user_id::text from private.book_invoices where id=$1::uuid";
const EVENTS: &str = "
select r.id::text, r.amount::text, r.currency, r.paid_at::text, r.reference,
       p.display_name, r.created_at::text, r.voided_at::text, r.void_reason
from private.book_receipts r left join private.invoice_payment_recorders p on p.payment_id=r.id
where r.invoice_id=$1::uuid order by r.created_at,r.id limit $2";

impl InvoiceRepository {
    pub async fn timeline(
        &self,
        session: InvoiceSession,
        request: PaymentRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(&session, false, "/rpc/invoice_payments")
            .await?;
        // A hidden or missing parent must never look like an empty payment history.
        let owner: String = sqlx::query_scalar(OWNER)
            .bind(&request.p_invoice_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ReadError::Denied)?;
        if owner != session.actor.to_string() {
            let allowed: Option<bool> =
                sqlx::query_scalar("select exists(select from private.reader_grants where permission='finance.manage')")
                    .fetch_one(&mut *tx)
                    .await?;
            if allowed != Some(true) {
                return Err(ReadError::Denied);
            }
        }
        sqlx::query("set local time zone 'UTC'")
            .execute(&mut *tx)
            .await?;
        let rows = sqlx::query(EVENTS)
            .bind(request.p_invoice_id)
            .bind(MAX_PAYMENTS as i64 + 1)
            .fetch_all(&mut *tx)
            .await?;
        if rows.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || encode(rows))
            .await
            .map_err(|_| ReadError::Unavailable)?
    }
}

fn encode(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<u8>, ReadError> {
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        let name = row
            .try_get::<Option<&str>, _>("display_name")?
            .ok_or(ReadError::Denied)?;
        let voided = row
            .try_get::<Option<&str>, _>("voided_at")?
            .map(instant)
            .transpose()?;
        let amount = money(cents(row.try_get("amount")?)?).map_err(|_| ReadError::Invalid)?;
        events.push(json!({
            "id": row.try_get::<&str,_>("id")?,
            "amount": amount,
            "currency": row.try_get::<&str,_>("currency")?,
            "paid_at": instant(row.try_get("paid_at")?)?,
            "reference": row.try_get::<&str,_>("reference")?,
            "recorded_by_name": name,
            "created_at": instant(row.try_get("created_at")?)?,
            "voided_at": voided,
            "void_reason": row.try_get::<Option<&str>,_>("void_reason")?,
        }));
    }
    serde_json::to_vec(&events).map_err(|_| ReadError::Invalid)
}
