//! Receipt and creation-ordered invoice reads. One transaction selects the
//! page and its children. Each receipt appears once, even with multiple claims
//! and payments. No payment amounts or dates are aggregated in PostgreSQL.
mod dao;
pub(crate) mod history {
    //! Filter and rank an authorized snapshot before serializing a page.
    use super::dao::Invoice;
    use super::{Activity, Page, ReadError, cents, instant, parse_rfc3339, parse_uuid_bytes};
    use jiff::civil::Date;
    use serde::Deserialize;
    use serde_json::{Value, json};
    use std::{cmp::Reverse, collections::HashMap};

    const FIRST: &str = "0001-01-01";
    pub(in crate::invoice_repository) fn day(s: &str) -> Option<Date> {
        if s.len() != 10
            || !s.is_ascii()
            || !s.starts_with(|c: char| c.is_ascii_digit())
            || &s[4..5] != "-"
            || &s[7..8] != "-"
        {
            return None;
        }
        let date = Date::new(
            s[..4].parse().ok()?,
            s[5..7].parse().ok()?,
            s[8..].parse().ok()?,
        )
        .ok()?;
        (date.year() > 0 && date.to_string() == s).then_some(date)
    }

    #[derive(Default, Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "InvoiceHistoryFilters"))]
    #[serde(default, deny_unknown_fields)]
    pub(crate) struct Filters {
        search: String,
        status: String,
        currency: String,
        label: String,
    }

    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "InvoiceHistoryCursor"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Cursor {
        rank: u8,
        due: String,
        created_at: String,
        id: String,
    }
    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "InvoiceHistoryInput"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Input {
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
        p_all: bool,
        p_today: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Filters>", optional))]
        p_filters: Filters,
        p_cursor: Option<Cursor>,
        #[serde(default = "default_limit")]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<usize>", optional))]
        p_limit: usize,
    }

    fn default_limit() -> usize {
        40
    }
    fn micros(s: &str) -> Option<i128> {
        match s {
            "infinity" => Some(i128::MAX),
            "-infinity" => Some(i128::MIN),
            _ => {
                let time = parse_rfc3339(s)?;
                (!s.starts_with("0000") && time.subsec_nanosecond() % 1000 == 0)
                    .then_some(time.as_nanosecond() / 1000)
            }
        }
    }
    type Key = (u8, String, Reverse<i128>, String);
    pub(super) struct History {
        today: Option<Date>,
        filters: Filters,
        after: Option<Key>,
        limit: usize,
    }
    impl History {
        pub(super) fn parse(body: &[u8]) -> Option<(bool, Self, Page)> {
            let body = if body.is_empty() {
                b"{}".as_slice()
            } else {
                body
            };
            if body.iter().copied().find(|c| !c.is_ascii_whitespace()) != Some(b'{') {
                return None;
            }
            let shape: Value = serde_json::from_slice(body).ok()?;
            if shape.get("p_filters").is_some_and(|v| !v.is_object())
                || shape
                    .get("p_cursor")
                    .is_some_and(|v| !v.is_null() && !v.is_object())
            {
                return None;
            }
            let input: Input = serde_json::from_slice(body).ok()?;
            let today = match input.p_today {
                Some(s) => Some(day(&s)?),
                None => None,
            };
            let mut f = input.p_filters;
            f.search = f.search.trim_matches(' ').to_lowercase();
            if !(1..=80).contains(&input.p_limit)
                || f.search.chars().count() > 160
                || f.label.chars().count() > 50
                || !matches!(
                    f.status.as_str(),
                    "" | "submitted" | "approved" | "paid" | "rejected" | "cancelled"
                )
                || !matches!(f.currency.as_str(), "" | "EUR" | "AUD" | "USD" | "CHF")
            {
                return None;
            }
            // Creation-order exports need only a page and one lookahead row.
            // Ranking or filtering needs the complete authorized candidate set.
            let mut page = Page::default();
            if today.is_none() {
                if let Some(cursor) = &input.p_cursor {
                    page.p_before_at = Some(cursor.created_at.clone());
                    page.p_before_id = Some(cursor.id.clone());
                }
                if f.search.is_empty()
                    && f.status.is_empty()
                    && f.currency.is_empty()
                    && f.label.is_empty()
                {
                    page.p_page_limit = Some(input.p_limit as u16 + 1);
                }
            }
            let after = if let Some(c) = input.p_cursor {
                if c.rank > 5 || (today.is_none() && (c.rank != 0 || c.due != FIRST)) {
                    return None;
                }
                if !matches!(c.due.as_str(), "infinity" | "-infinity") {
                    day(&c.due)?;
                }
                parse_uuid_bytes(&c.id).ok()?;
                let stamp = micros(&c.created_at)?;
                Some((c.rank, c.due, Reverse(stamp), c.id.to_ascii_lowercase()))
            } else {
                None
            };
            Some((
                input.p_all,
                Self {
                    today,
                    filters: f,
                    after,
                    limit: input.p_limit,
                },
                page,
            ))
        }

        pub(super) fn select(
            &self,
            rows: Vec<Invoice>,
            activity: &HashMap<String, Activity>,
        ) -> Result<(Vec<Invoice>, Value), ReadError> {
            let mut selected = Vec::new();
            let f = &self.filters;
            for row in rows {
                let status: &str = row.status.as_str();
                if (!f.status.is_empty() && f.status != status)
                    || (!f.currency.is_empty() && f.currency != row.currency.as_str())
                    || (!f.label.is_empty() && !row.labels.contains(&f.label))
                {
                    continue;
                }
                if !f.search.is_empty() {
                    let name = row.display_name.as_deref().ok_or(ReadError::Denied)?;
                    let text = format!("{} {} {}", row.number.as_str(), name, row.note.as_str());
                    if !text.to_lowercase().contains(&f.search) {
                        continue;
                    }
                }
                let id = row.id.clone();
                let (rank, due) = if let Some(today) = self.today {
                    let due: &str = row.due_on.as_str();
                    let paid = activity.get(&id).map_or(0, |a| a.cents);
                    let total = cents(row.total_amount.as_str())?;
                    (
                        priority(
                            status,
                            total,
                            paid,
                            today,
                            day(row.issued_on.as_str()),
                            day(due),
                        ),
                        due,
                    )
                } else {
                    (0, FIRST)
                };
                let key = (
                    rank,
                    due.to_owned(),
                    Reverse(micros(&instant(row.created_at.as_str())?).ok_or(ReadError::Invalid)?),
                    id,
                );
                if self.after.as_ref().is_none_or(|after| key > *after) {
                    selected.push((key, row))
                }
            }
            let more = selected.len() > self.limit;
            if more {
                selected.select_nth_unstable_by(self.limit, |a, b| a.0.cmp(&b.0));
                selected.truncate(self.limit);
            }
            selected.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            let next = if more {
                let at = instant(&selected[self.limit - 1].1.created_at)?;
                let (rank, due, _, id) = &selected[self.limit - 1].0;
                json!({"rank":rank,"due":due,"created_at":at,"id":id})
            } else {
                Value::Null
            };
            Ok((selected.into_iter().map(|(_, row)| row).collect(), next))
        }
    }

    fn priority(
        status: &str,
        total: i64,
        paid: i64,
        today: Date,
        issued: Option<Date>,
        due: Option<Date>,
    ) -> u8 {
        if matches!(status, "rejected" | "cancelled") {
            return 5;
        }
        if status == "paid" || (total > 0 && paid >= total) {
            return 4;
        }
        let (Some(issued), Some(due)) = (issued, due) else {
            return 5;
        };
        if due < today {
            0
        } else if (due - today).get_days() <= 7 {
            1
        } else if due > issued
            && i64::from((today - issued).get_days()) * 2 >= i64::from((due - issued).get_days())
        {
            2
        } else {
            3
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn ordering_and_boundaries() {
            let today = day("2026-12-10").unwrap();
            let issued = day("2026-11-30");
            for (status, paid, due, rank) in [
                ("approved", 99, "2026-12-09", 0),
                ("approved", 0, "2026-12-17", 1),
                ("approved", 0, "2026-12-20", 2),
                ("submitted", 0, "2026-12-21", 3),
                ("approved", 100, "2026-12-01", 4),
                ("paid", 0, "infinity", 4),
                ("approved", 0, "infinity", 5),
                ("rejected", 110, "2026-12-01", 5),
                ("cancelled", 100, "2026-12-01", 5),
            ] {
                assert_eq!(priority(status, 100, paid, today, issued, day(due)), rank);
            }
        }
        #[test]
        fn creation_export_lookahead_and_cursor() {
            let (_,_,p)=History::parse(br#"{"p_limit":80,"p_cursor":{"rank":0,"due":"0001-01-01","created_at":"2026-01-01T10:00:00Z","id":"11111111-1111-4111-8111-111111111111"}}"#).unwrap();
            assert_eq!(p.p_page_limit, Some(81));
            assert_eq!(p.p_before_at.as_deref(), Some("2026-01-01T10:00:00Z"));
            assert_eq!(
                micros("2026-01-01T10:00:00Z"),
                micros("2026-01-01T11:00:00+01:00")
            );
            for s in [
                r#"{"p_filters":[]}"#,
                r#"{"p_cursor":[]}"#,
                r#"{"p_filters":{"currency":"ABC"}}"#,
                r#"{"p_today":"2026-02-29"}"#,
            ] {
                assert!(History::parse(s.as_bytes()).is_none());
            }
        }
    }
}
pub(super) use history::day;
mod timeline {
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
        for (id, amount, currency, paid_at, reference, name, created_at, voided_at, void_reason) in
            rows
        {
            let name = name.ok_or(ReadError::Denied)?;
            let voided = voided_at.as_deref().map(instant).transpose()?;
            let amount = money(cents(&amount)?).map_err(|_| ReadError::Invalid)?;
            events.push(json!({"id":id,"amount":amount,"currency":currency,"paid_at":instant(&paid_at)?,"reference":reference,
        "recorded_by_name":name,"created_at":instant(&created_at)?,"voided_at":voided,"void_reason":void_reason}));
        }
        serde_json::to_vec(&events).map_err(|_| ReadError::Invalid)
    }
}
use super::{
    InvoiceRepository, InvoiceSession, MAX_INVOICES, MAX_PAYMENTS, ReadError, invoice_cents,
    parse_uuid_bytes,
};
use luminovia_domain::dashboard::money;
use serde::Deserialize;
use serde_json::json;

use std::collections::HashMap;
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
                    let date = parse_rfc3339(at)?;
                    if at.starts_with("0000") || date.subsec_nanosecond() % 1000 != 0 {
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
/// Parse a strict RFC 3339 timestamp with an explicit UTC offset (`Z`/`z` or `±HH:MM`).
/// Rejects RFC 9557 annotations, omitted seconds or offsets, basic ISO forms,
/// comma fractions, hour 24, and leap second 60 before delegating to `jiff`.
pub(in crate::invoice_repository) fn parse_rfc3339(s: &str) -> Option<jiff::Timestamp> {
    let b = s.as_bytes();
    if b.len() < 20
        || !b[..4].iter().all(u8::is_ascii_digit)
        || b[4] != b'-'
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || b[7] != b'-'
        || !b[8..10].iter().all(u8::is_ascii_digit)
        || !matches!(b[10], b'T' | b't' | b' ')
        || !b[11..13].iter().all(u8::is_ascii_digit)
        || b[13] != b':'
        || !b[14..16].iter().all(u8::is_ascii_digit)
        || b[16] != b':'
        || !b[17..19].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let hour = (b[11] - b'0') * 10 + (b[12] - b'0');
    let minute = (b[14] - b'0') * 10 + (b[15] - b'0');
    let second = (b[17] - b'0') * 10 + (b[18] - b'0');
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let mut pos = 19;
    if b.get(pos) == Some(&b'.') {
        pos += 1;
        let frac_start = pos;
        while b.get(pos).is_some_and(u8::is_ascii_digit) {
            pos += 1;
        }
        if pos == frac_start {
            return None;
        }
    }
    match &b[pos..] {
        [b'Z' | b'z'] => {}
        [b'+' | b'-', h1, h2, b':', m1, m2]
            if h1.is_ascii_digit()
                && h2.is_ascii_digit()
                && m1.is_ascii_digit()
                && m2.is_ascii_digit() =>
        {
            let oh = (h1 - b'0') * 10 + (h2 - b'0');
            let om = (m1 - b'0') * 10 + (m2 - b'0');
            if oh > 23 || om > 59 {
                return None;
            }
        }
        _ => return None,
    }
    s.parse::<jiff::Timestamp>().ok()
}
pub(super) fn instant(value: &str) -> Result<String, ReadError> {
    if matches!(value, "infinity" | "-infinity") {
        return Ok(value.into());
    }
    let utc = value.strip_suffix("+00").ok_or(ReadError::Invalid)?;
    let formatted = format!("{}+00:00", utc.replace(' ', "T"));
    parse_rfc3339(&formatted).ok_or(ReadError::Invalid)?;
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
