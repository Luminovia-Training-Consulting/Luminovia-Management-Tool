//! Filter and rank an authorized snapshot before serializing a page.
use super::dao::Invoice;
use super::{Activity, Page, ReadError, cents, instant, parse_uuid_bytes};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cmp::Reverse, collections::HashMap};
use time::{Date, OffsetDateTime, format_description::well_known::Rfc3339};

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
    let date = Date::from_calendar_date(
        s[..4].parse().ok()?,
        s[5..7].parse::<u8>().ok()?.try_into().ok()?,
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
            let time = OffsetDateTime::parse(s, &Rfc3339).ok()?;
            (time.year() > 0 && time.nanosecond() % 1000 == 0)
                .then_some(time.unix_timestamp_nanos() / 1000)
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
    } else if (due - today).whole_days() <= 7 {
        1
    } else if due > issued && (today - issued).whole_days() * 2 >= (due - issued).whole_days() {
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
