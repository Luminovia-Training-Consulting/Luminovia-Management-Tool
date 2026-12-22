//! Receipt and creation-ordered invoice reads. One transaction selects the
//! page and its children. Each receipt appears once, even with multiple claims
//! and payments. No payment amounts or dates are aggregated in PostgreSQL.
mod dao;
pub(crate) mod history;
pub(super) use history::day;
mod timeline;
use super::{
    InvoiceRepository, InvoiceSession, MAX_INVOICES, MAX_PAYMENTS, ReadError, invoice_cents,
    parse_uuid_bytes,
};
use crate::dashboard::money;
use serde::Deserialize;
use serde_json::json;

use std::collections::HashMap;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
pub use timeline::PaymentRequest;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InvoiceRecordInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Exact {
    p_invoice_id: String,
    p_all: Option<bool>,
}
#[derive(Deserialize, Default)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InvoiceRecordsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_all: Option<bool>,
    p_page_limit: Option<u16>,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
}

pub struct RecordRequest {
    all: bool,
    invoice: Option<String>,
    history: Option<history::History>,
    page: Page,
}
impl RecordRequest {
    pub fn history(body: &[u8]) -> Option<Self> {
        let (all, history, page) = history::History::parse(body)?;
        Some(Self {
            all,
            invoice: None,
            history: Some(history),
            page,
        })
    }

    pub fn parse(body: &[u8], exact: bool) -> Option<Self> {
        if body.is_empty() && !exact {
            return Self::parse(b"{}", false);
        }
        if exact {
            let req: Exact = super::arguments(body)?;
            parse_uuid_bytes(&req.p_invoice_id).ok()?;
            return Some(Self {
                history: None,
                all: req.p_all.unwrap_or(false),
                invoice: Some(req.p_invoice_id),
                page: Page::default(),
            });
        }
        let page: Page = super::arguments(body)?;
        if page.p_page_limit.is_some_and(|n| !(1..=250).contains(&n)) {
            return None;
        }
        match (&page.p_before_at, &page.p_before_id) {
            (None, None) => {}
            (Some(at), Some(id)) if page.p_page_limit.is_some() => {
                parse_uuid_bytes(id).ok()?;
                if !matches!(at.as_str(), "infinity" | "-infinity") {
                    let date = OffsetDateTime::parse(at, &Rfc3339).ok()?;
                    if date.year() < 1 || date.nanosecond() % 1000 != 0 {
                        return None;
                    }
                }
            }
            _ => return None,
        }
        Some(Self {
            history: None,
            all: page.p_all.unwrap_or(false),
            invoice: None,
            page,
        })
    }
}

#[derive(Default)]
struct Activity {
    claims: Vec<String>,
    cents: i64,
    last: Option<String>,
}
pub(super) fn instant(value: &str) -> Result<String, ReadError> {
    if matches!(value, "infinity" | "-infinity") {
        return Ok(value.into());
    }
    let utc = value.strip_suffix("+00").ok_or(ReadError::Invalid)?;
    let formatted = format!("{}+00:00", utc.replace(' ', "T"));
    OffsetDateTime::parse(&formatted, &Rfc3339).map_err(|_| ReadError::Invalid)?;
    Ok(formatted)
}
pub(super) fn cents(value: &str) -> Result<i64, ReadError> {
    invoice_cents(value)
        .and_then(|n| n.try_into().ok())
        .ok_or(ReadError::Invalid)
}
impl Activity {
    fn apply(&mut self, amount: &str, paid: &str) -> Result<(), ReadError> {
        self.cents = self
            .cents
            .checked_add(cents(amount)?)
            .ok_or(ReadError::Invalid)?;
        // ISO UTC with the same offset. A fractional part sorts after +00:00.
        let stamp = instant(paid)?;
        if self.last.as_ref().is_none_or(|last| last < &stamp) {
            self.last = Some(stamp);
        }
        Ok(())
    }
}

impl InvoiceRepository {
    pub async fn records(
        &self,
        session: InvoiceSession,
        request: RecordRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let path = if request.history.is_some() {
            "/rpc/invoice_history"
        } else if request.invoice.is_some() {
            "/rpc/invoice_record"
        } else {
            "/rpc/invoice_records"
        };
        let mut tx = self.scoped(&session, request.all, path).await?;
        super::context_dao::utc(&mut tx).await?;
        let owner = (!request.all).then(|| session.actor.to_string());
        let limit = if request.invoice.is_some() {
            1
        } else {
            request
                .page
                .p_page_limit
                .map(u64::from)
                .unwrap_or(MAX_INVOICES as u64 + 1)
        };
        let rows = dao::invoices(
            &mut tx,
            owner.as_deref(),
            request.invoice.as_deref(),
            &request.page,
            limit,
        )
        .await?;
        if rows.len() > MAX_INVOICES {
            return Err(ReadError::TooLarge);
        }
        let ids = rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>();
        if ids.is_empty() {
            tx.commit().await?;
            return Ok(if request.history.is_some() {
                br#"{"items":[],"next_cursor":null}"#.to_vec()
            } else {
                b"[]".to_vec()
            });
        }
        // The document access policy is expensive. Check each distinct
        // version once per snapshot, even for invoices sharing a document.
        let versions = rows
            .iter()
            .map(|row| row.document_version_id.as_str())
            .collect::<std::collections::HashSet<_>>();
        let documents = dao::documents(&mut tx, &versions.into_iter().collect::<Vec<_>>()).await?;
        let claims = dao::claims(&mut tx, &ids).await?;
        if claims.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let payments = dao::payments(&mut tx, &ids).await?;
        if payments.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || {
            render(rows, request.history, documents, claims, payments)
        })
        .await
        .map_err(|_| ReadError::Unavailable)?
    }
}

fn render(
    rows: Vec<dao::Invoice>,
    history: Option<history::History>,
    documents: Vec<(String, String)>,
    claims: Vec<(String, String)>,
    payments: Vec<(String, String, String)>,
) -> Result<Vec<u8>, ReadError> {
    let documents = documents.into_iter().collect::<HashMap<_, _>>();
    let mut activity = HashMap::<String, Activity>::new();
    for (id, claim) in claims {
        activity.entry(id).or_default().claims.push(claim);
    }
    for (id, amount, paid) in payments {
        activity.entry(id).or_default().apply(&amount, &paid)?;
    }
    let (rows, cursor) = if let Some(h) = &history {
        h.select(rows, &activity)?
    } else {
        (rows, serde_json::Value::Null)
    };
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.id;
        let mut details = activity.remove(&id).unwrap_or_default();
        details.claims.sort_unstable();
        result.push(json!({
            "id": id,
            "user_id": &row.user_id,
            "user_name": row.display_name.ok_or(ReadError::Denied)?,
            "number": &row.number,
            "issued_on": &row.issued_on,
            "due_on": &row.due_on,
            "currency": &row.currency,
            "total_amount": money(cents(&row.total_amount)?).map_err(|_| ReadError::Invalid)?,
            "paid_amount": money(details.cents).map_err(|_| ReadError::Invalid)?,
            "status": &row.status,
            "document_id": documents.get(&row.document_version_id).ok_or(ReadError::Denied)?,
            "document_version_id": &row.document_version_id,
            "claim_ids": details.claims,
            "created_at": instant(&row.created_at)?,
            "note": &row.note,
            "paid_at": details.last,
            "labels": row.labels,
        }));
    }
    if history.is_some() {
        serde_json::to_vec(&json!({"items":result,"next_cursor":cursor}))
    } else {
        serde_json::to_vec(&result)
    }
    .map_err(|_| ReadError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_requires_a_valid_pair_and_page_size() {
        for body in [
            "[]",
            r#"{"p_all":true,"actor":"x"}"#,
            r#"{"p_page_limit":251}"#,
            r#"{"p_before_at":"infinity"}"#,
        ] {
            assert!(RecordRequest::parse(body.as_bytes(), false).is_none());
        }
        for (at, valid) in [
            ("infinity", true),
            ("-infinity", true),
            ("2026-02-29T00:00:00Z", false),
            ("2026-02-28T00:00:00.123456Z", true),
        ] {
            let body = json!({"p_page_limit":1,"p_before_id":"11111111-1111-4111-8111-111111111111","p_before_at":at});
            assert_eq!(
                RecordRequest::parse(body.to_string().as_bytes(), false).is_some(),
                valid
            );
        }
    }

    #[test]
    fn unordered_payments_keep_latest_microsecond_and_exact_cents() {
        let mut a = Activity::default();
        for stamp in [
            "2026-01-01 10:00:00.1+00",
            "2026-01-01 10:00:00.100001+00",
            "2026-01-01 10:00:00+00",
        ] {
            assert!(a.apply("0.29", stamp).is_ok());
        }
        assert_eq!(a.cents, 87);
        assert_eq!(a.last.as_deref(), Some("2026-01-01T10:00:00.100001+00:00"));
    }
}
