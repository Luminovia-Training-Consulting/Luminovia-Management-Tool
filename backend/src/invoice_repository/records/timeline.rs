//! Reversals remain visible here even though receipt totals exclude them.
use super::dao;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, cents, instant, money,
    parse_uuid_bytes,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InvoicePaymentsInput"))]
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
        dao::authorize(&mut tx, &request.p_invoice_id, &session.actor.to_string()).await?;
        super::super::context_dao::utc(&mut tx).await?;
        let rows = dao::events(&mut tx, &request.p_invoice_id).await?;
        if rows.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || encode(rows))
            .await
            .map_err(|_| ReadError::Unavailable)?
    }
}

fn encode(rows: Vec<dao::Event>) -> Result<Vec<u8>, ReadError> {
    let mut events = Vec::with_capacity(rows.len());
    for (id, amount, currency, paid_at, reference, name, created_at, voided_at, void_reason) in rows
    {
        let name = name.ok_or(ReadError::Denied)?;
        let voided = voided_at.as_deref().map(instant).transpose()?;
        let amount = money(cents(&amount)?).map_err(|_| ReadError::Invalid)?;
        events.push(json!({"id":id,"amount":amount,"currency":currency,"paid_at":instant(&paid_at)?,"reference":reference,
        "recorded_by_name":name,"created_at":instant(&created_at)?,"voided_at":voided,"void_reason":void_reason}));
    }
    serde_json::to_vec(&events).map_err(|_| ReadError::Invalid)
}
