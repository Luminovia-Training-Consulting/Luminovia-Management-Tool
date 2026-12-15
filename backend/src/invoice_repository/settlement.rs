//! Customer receivables. Reversals are separate ledger events. Use one
//! repeatable-read snapshot and signed minor units even on overpaid invoices.
mod position;
pub(super) mod reconciliation;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, parse_uuid_bytes,
    period::bounded,
    records::{cents, instant},
};
pub(super) use position::Position;
pub use reconciliation::{AssignmentExport, ReconcileRequest};
pub(super) use reconciliation::{Bill, decimal, load_balances};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    p_invoice_id: String,
}
pub struct SettlementRequest {
    id: String,
    company: bool,
}
impl SettlementRequest {
    pub fn parse(body: &[u8], company: bool) -> Option<Self> {
        let args: Args = super::arguments(body)?;
        parse_uuid_bytes(&args.p_invoice_id).ok()?;
        Some(Self {
            id: args.p_invoice_id.to_ascii_lowercase(),
            company,
        })
    }
}
#[derive(Default)]
pub(super) struct Balance {
    pub(super) original: i128,
    credit: i128,
    received: i128,
    refunded: i128,
}
pub(super) fn fixed(n: i128) -> Result<String, ReadError> {
    if n.unsigned_abs() > 999_999_999_999 {
        return Err(ReadError::Invalid);
    }
    let sign = if n < 0 { "-" } else { "" };
    Ok(format!("{}{}.{:02}", sign, n.abs() / 100, n.abs() % 100))
}
impl Balance {
    pub(super) fn net(&self) -> i128 {
        self.original - self.credit
    }
    pub(super) fn retained(&self) -> i128 {
        self.received - self.refunded
    }
    pub(super) fn outstanding(&self) -> i128 {
        (self.net() - self.retained()).max(0)
    }
    fn refund_due(&self) -> i128 {
        (self.retained() - self.net()).max(0)
    }
    fn status(&self) -> &'static str {
        if self.refund_due() > 0 {
            "refund_due"
        } else if self.outstanding() == 0 {
            if self.refunded > 0 {
                "refunded"
            } else if self.net() == 0 {
                "fully_credited"
            } else {
                "settled"
            }
        } else if self.retained() > 0 {
            "partially_paid"
        } else {
            "open"
        }
    }
    fn render(&self) -> Result<Value, ReadError> {
        Ok(
            json!({"original_total":fixed(self.original)?,"credit_total":fixed(self.credit)?,
 "net_total":fixed(self.net())?,"received_total":fixed(self.received)?,
 "refunded_total":fixed(self.refunded)?,"retained_total":fixed(self.retained())?,
 "outstanding_total":fixed(self.outstanding())?,"refund_due_total":fixed(self.refund_due())?,
 "status":self.status()}),
        )
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    Credit,
    Payment,
    Refund,
}
impl Entry {
    fn field(self) -> &'static str {
        match self {
            Self::Credit => "credit_applications",
            Self::Refund => "refunds",
            Self::Payment => "payments",
        }
    }
    // A company statement, or an unrelated movement family while posting,
    // only needs the signed amounts. Never retrieve private labels there.
    fn amounts(self) -> &'static str {
        match self {
            Self::Credit => {
                "select amount::text,reverses_id::text from private.settlement_credits where invoice_id=$1::text::uuid limit $2"
            }
            Self::Payment => {
                "select amount::text,reverses_id::text from private.settlement_payments where invoice_id=$1::text::uuid limit $2"
            }
            Self::Refund => {
                "select amount::text,reverses_id::text from private.settlement_refunds where invoice_id=$1::text::uuid limit $2"
            }
        }
    }
    fn query(self) -> &'static str {
        match self {
            Self::Credit => {
                "select id::text,amount::text,reverses_id::text,reference,created_at::text,credit_note_id::text,reason from private.settlement_credits e where invoice_id=$1::text::uuid order by e.created_at,e.id limit $2"
            }
            Self::Payment => {
                "select id::text,amount::text,reverses_id::text,reference,paid_at::text from private.settlement_payments e where invoice_id=$1::text::uuid order by e.created_at,e.id limit $2"
            }
            Self::Refund => {
                "select id::text,amount::text,reverses_id::text,reference,created_at::text,refunded_at::text from private.settlement_refunds e where invoice_id=$1::text::uuid order by e.created_at,e.id limit $2"
            }
        }
    }
    fn apply(self, row: &PgRow, balance: &mut Balance) -> Result<i128, ReadError> {
        let amount = i128::from(cents(row.try_get("amount")?)?);
        let change = if row.try_get::<Option<&str>, _>("reverses_id")?.is_some() {
            -amount
        } else {
            amount
        };
        match self {
            Self::Credit => balance.credit += change,
            Self::Payment => balance.received += change,
            Self::Refund => balance.refunded += change,
        }
        Ok(change)
    }
    fn detail(self, row: &PgRow, currency: &str) -> Result<Value, ReadError> {
        let optional = |field: &str| row.try_get::<Option<&str>, _>(field);
        let mut item = json!({"id":row.try_get::<&str,_>("id")?,"amount":row.try_get::<&str,_>("amount")?,
 "reverses_id":optional("reverses_id")?,"reference":optional("reference")?});
        if !matches!(self, Self::Payment) {
            item["created_at"] = json!(instant(row.try_get("created_at")?)?);
        }
        match self {
            Self::Credit => {
                item["credit_note_id"] = json!(optional("credit_note_id")?);
                item["reason"] = json!(optional("reason")?);
            }
            Self::Payment => {
                item["paid_at"] = json!(instant(row.try_get("paid_at")?)?);
                item["currency"] = json!(currency);
                item["voided_at"] = Value::Null;
                item["void_reason"] = Value::Null;
            }
            Self::Refund => {
                item["refunded_at"] = json!(optional("refunded_at")?.map(instant).transpose()?)
            }
        }
        Ok(item)
    }
}
impl InvoiceRepository {
    pub async fn settlement(
        &self,
        session: InvoiceSession,
        request: SettlementRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let path = if request.company {
            "/rpc/accounting_company_settlement"
        } else {
            "/rpc/accounting_customer_settlement"
        };
        let mut tx = self.scoped(&session, false, path).await?;
        let projection = if request.company {
            "select currency,total_amount::text,gross from private.settlement_invoices where id=$1::text::uuid and member"
        } else {
            "select currency,total_amount::text,gross,number,document_id::text,document_version_id::text
             from private.settlement_invoices where id=$1::text::uuid"
        };
        let invoice = sqlx::query(projection)
            .bind(&request.id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ReadError::Denied)?;
        let currency: &str = invoice.try_get("currency")?;
        let manage = !request.company && invoice.try_get::<bool, _>("gross")?;
        let mut balance = Balance {
            original: i128::from(cents(invoice.try_get("total_amount")?)?),
            ..Default::default()
        };
        let mut data = json!({"invoice_id":request.id,"currency":currency,"can_manage":manage,"credit_applications":null,"refunds":null});
        if manage {
            data["invoice_number"] = json!(invoice.try_get::<&str, _>("number")?);
            data["invoice_pdf"] = json!({"document_id":invoice.try_get::<Option<&str>,_>("document_id")?,
 "document_version_id":invoice.try_get::<Option<&str>,_>("document_version_id")?});
        }
        ledger(
            &mut tx,
            &request.id,
            currency,
            &mut balance,
            manage,
            &mut data,
        )
        .await?;
        tx.commit().await?;
        let totals = balance.render()?;
        for (k, v) in totals.as_object().ok_or(ReadError::Invalid)? {
            data[k] = v.clone();
        }
        serde_json::to_vec(&data).map_err(|_| ReadError::Invalid)
    }
}

async fn ledger(
    db: &mut sqlx::PgConnection,
    invoice_id: &str,
    currency: &str,
    balance: &mut Balance,
    manage: bool,
    data: &mut Value,
) -> Result<(), ReadError> {
    for kind in [Entry::Credit, Entry::Payment, Entry::Refund] {
        let rows = bounded(
            sqlx::query(if manage { kind.query() } else { kind.amounts() })
                .bind(invoice_id)
                .bind(MAX_PAYMENTS as i64 + 1)
                .fetch_all(&mut *db)
                .await?,
        )?;
        let mut details = Vec::with_capacity(if manage { rows.len() } else { 0 });
        for row in rows {
            kind.apply(&row, balance)?;
            if manage {
                details.push(kind.detail(&row, currency)?);
            }
        }
        if manage {
            data[kind.field()] = Value::Array(details);
        }
    }
    Ok(())
}
