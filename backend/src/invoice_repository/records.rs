//! Receipt and creation-ordered invoice reads. One transaction selects the
//! page and its children. Each receipt appears once, even with multiple claims
//! and payments. No payment amounts or dates are aggregated in PostgreSQL.
mod history;
mod timeline;
use super::{
    InvoiceRepository, InvoiceSession, MAX_INVOICES, MAX_PAYMENTS, ReadError, invoice_cents,
    parse_uuid_bytes,
};
use crate::dashboard::money;
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;
use std::collections::HashMap;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
pub use timeline::PaymentRequest;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exact {
    p_invoice_id: String,
    p_all: Option<bool>,
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Page {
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
        if body.iter().copied().find(|c| !c.is_ascii_whitespace()) != Some(b'{') {
            return None;
        }
        if exact {
            let req: Exact = serde_json::from_slice(body).ok()?;
            parse_uuid_bytes(&req.p_invoice_id).ok()?;
            return Some(Self {
                history: None,
                all: req.p_all.unwrap_or(false),
                invoice: Some(req.p_invoice_id),
                page: Page::default(),
            });
        }
        let page: Page = serde_json::from_slice(body).ok()?;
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

const RECORDS: &str = "
select i.id::text, i.user_id::text, p.display_name, i.number, i.issued_on::text, i.due_on::text,
       i.currency, i.total_amount::text, i.status::text, i.document_version_id::text,
       i.created_at::text, i.note, i.labels
from public.invoices i
left join public.profiles p on p.id=i.user_id
where ($1::uuid is null or i.user_id=$1::uuid)
  and ($2::uuid is null or i.id=$2::uuid)
  and ($3::text::timestamptz is null or i.created_at < $3::text::timestamptz
       or (i.created_at=$3::text::timestamptz and i.id > $4::uuid))
order by i.created_at desc, i.id limit $5";
const DOCUMENTS: &str = "select id::text,document_id::text from public.document_versions
 where id=any($1::text[]::uuid[])";
const CLAIMS: &str = "select invoice_id::text,claim_id::text from public.invoice_items
 where invoice_id=any($1::text[]::uuid[]) limit $2";
const PAYMENTS: &str =
    "select invoice_id::text,amount::text,paid_at::text from public.payment_records
 where invoice_id=any($1::text[]::uuid[]) and voided_at is null limit $2";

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
        sqlx::query("set local time zone 'UTC'")
            .execute(&mut *tx)
            .await?;
        let owner = (!request.all).then(|| session.actor.to_string());
        let limit = if request.invoice.is_some() {
            1
        } else {
            request
                .page
                .p_page_limit
                .map(i64::from)
                .unwrap_or(MAX_INVOICES as i64 + 1)
        };
        let rows = sqlx::query(RECORDS)
            .bind(owner)
            .bind(request.invoice)
            .bind(request.page.p_before_at)
            .bind(request.page.p_before_id)
            .bind(limit)
            .fetch_all(&mut *tx)
            .await?;
        if rows.len() > MAX_INVOICES {
            return Err(ReadError::TooLarge);
        }
        let ids = rows
            .iter()
            .map(|r| r.try_get::<String, _>("id"))
            .collect::<Result<Vec<_>, _>>()?;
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
            .map(|row| row.try_get::<&str, _>("document_version_id"))
            .collect::<Result<std::collections::HashSet<_>, _>>()?;
        let documents: Vec<(String, String)> = sqlx::query_as(DOCUMENTS)
            .bind(versions.into_iter().collect::<Vec<_>>())
            .fetch_all(&mut *tx)
            .await?;
        let claims: Vec<(String, String)> = sqlx::query_as(CLAIMS)
            .bind(&ids)
            .bind(MAX_PAYMENTS as i64 + 1)
            .fetch_all(&mut *tx)
            .await?;
        let payments: Vec<(String, String, String)> = sqlx::query_as(PAYMENTS)
            .bind(&ids)
            .bind(MAX_PAYMENTS as i64 + 1)
            .fetch_all(&mut *tx)
            .await?;
        if claims.len() > MAX_PAYMENTS || payments.len() > MAX_PAYMENTS {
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
    rows: Vec<sqlx::postgres::PgRow>,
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
        let id: String = row.try_get("id")?;
        let mut details = activity.remove(&id).unwrap_or_default();
        details.claims.sort_unstable();
        let field = |key: &str| -> Result<&str, ReadError> {
            row.try_get::<Option<&str>, _>(key)?
                .ok_or(ReadError::Denied)
        };
        result.push(json!({
            "id": id,
            "user_id": field("user_id")?,
            "user_name": field("display_name")?,
            "number": field("number")?,
            "issued_on": field("issued_on")?,
            "due_on": field("due_on")?,
            "currency": field("currency")?,
            "total_amount": money(cents(field("total_amount")?)?).map_err(|_| ReadError::Invalid)?,
            "paid_amount": money(details.cents).map_err(|_| ReadError::Invalid)?,
            "status": field("status")?,
            "document_id": documents.get(field("document_version_id")?).ok_or(ReadError::Denied)?,
            "document_version_id": field("document_version_id")?,
            "claim_ids": details.claims,
            "created_at": instant(field("created_at")?)?,
            "note": field("note")?,
            "paid_at": details.last,
            "labels": row.try_get::<Vec<String>,_>("labels")?,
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
