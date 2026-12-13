//! Local invoice overview for a complete history page or one independently
//! authorised, exact-count invoice_records projection.
//!
//! The caller binds the current actor, authorised scope and local day to the
//! history query. PostgreSQL still checks active membership and finance.manage
//! for all-user reads and excludes voided payments. No decision here grants
//! access, fetches data or combines records from separate snapshots.

use crate::forecast_inputs::Currency;
use crate::identifiers::UserId;
use crate::invoice_submission::calendar_deadline;
use std::collections::{BTreeMap, BTreeSet};

// The general RPC and export contract permits 80. The visible history query
// requests 40, so a larger response cannot be its trusted first page.
const PAGE_LIMIT: usize = 40;
const SEARCH_LIMIT: usize = 160;
const LABEL_LIMIT: usize = 50;
/// Transport cap for the unpaged RPC. Only the exact full count proves completeness.
pub const SNAPSHOT_LIMIT: usize = 1_000;
const TREND_MONTHS: usize = 12;
const MAX_SAFE_CENTS: u64 = (1_u64 << 53) - 1;

/// Keep invoice UUIDs distinct from user IDs, including during deduplication.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct InvoiceId(pub [u8; 16]);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    Own,
    All,
}

/// Bound to the authenticated query at read time, before any UI change.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Viewer {
    pub actor: UserId,
    pub scope: Scope,
}

/// The due-priority history cache additionally depends on the local day.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HistoryKey<'a> {
    pub viewer: Viewer,
    pub today: &'a str,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum InvoiceStatus {
    Submitted,
    Approved,
    Paid,
    Rejected,
    Cancelled,
}

/// Only the fields needed from a validated invoice_history record. The amount
/// slices must be original PostgreSQL numeric tokens, never JSON strings or
/// decimal text reconstructed from a binary float.
#[derive(Clone, Copy)]
pub struct Invoice<'a> {
    pub id: InvoiceId,
    pub issued_on: &'a str,
    pub currency: Currency,
    pub status: InvoiceStatus,
    pub labels: &'a [&'a str],
    pub total_amount: &'a str,
    pub paid_amount: &'a str,
}

/// Search fields exist only on the history page, never the totals-only read.
#[derive(Clone, Copy)]
pub struct HistoryRow<'a> {
    pub invoice: Invoice<'a>,
    pub user_id: UserId,
    pub number: &'a str,
    pub user_name: &'a str,
    pub note: Option<&'a str>,
}

/// A final page requested with a cursor is still only part of the history.
#[derive(Clone, Copy)]
pub struct HistoryPage<'a> {
    pub key: HistoryKey<'a>,
    pub requested_with_cursor: bool,
    pub has_next_cursor: bool,
    pub items: &'a [HistoryRow<'a>],
}

/// Only successful, unfiltered responses can supply local rows. Active
/// display filters may still be applied to those rows after validation.
pub enum History<'a> {
    Pending,
    Placeholder,
    Filtered,
    Failed,
    Unfiltered(&'a [HistoryPage<'a>]),
}

/// Display controls never restrict totals or the set of available labels.
#[derive(Default)]
pub struct Filters<'a> {
    pub search: &'a str,
    pub status: Option<InvoiceStatus>,
    pub currency: Option<Currency>,
    pub label: &'a str,
}

/// Capture the invoice_records overload when issuing the request. The paged
/// overload applies p_page_limit inside SQL, before PostgREST counts rows,
/// even on the first page. Response length alone cannot identify the overload.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum RecordsQuery {
    Unpaged,
    Paged,
}

/// The reduced invoice_records selection contains no owner or search fields.
/// Bind the viewer, overload and REST limit to the trusted query context.
/// The adapter must validate wire UUIDs and the selected fields before mapping.
pub struct RecordsSnapshot<'a> {
    pub viewer: Viewer,
    pub query: RecordsQuery,
    /// REST transport limit, independent of any SQL p_page_limit argument.
    pub requested_limit: usize,
    pub requested_with_cursor: bool,
    pub exact_count: Option<usize>,
    pub items: &'a [Invoice<'a>],
}

/// Decimal strings mirror the overview schema and retain both minor digits.
#[derive(Debug, Eq, PartialEq)]
pub struct CurrencyAmounts {
    pub currency: Currency,
    pub invoiced: String,
    pub paid: String,
    pub outstanding: String,
}

#[derive(Debug, Eq, PartialEq)]
pub struct MonthAmounts<'a> {
    pub month: &'a str,
    pub amounts: CurrencyAmounts,
}

#[derive(Debug, Eq, PartialEq)]
pub struct InvoiceOverview<'a> {
    pub labels: Vec<&'a str>,
    pub totals: Vec<CurrencyAmounts>,
    pub months: Vec<MonthAmounts<'a>>,
}

/// A fallback requests invoice_records for the current viewer. No rows,
/// filters, labels or identifiers from an unusable page accompany it.
#[derive(Debug, Eq, PartialEq)]
pub enum OverviewDecision<'a> {
    Disabled,
    AwaitHistory,
    ReadSnapshot(Viewer),
    Local {
        overview: InvoiceOverview<'a>,
        visible: Vec<InvoiceId>,
    },
}

/// Use None for a focused invoice or when the current viewer may not read.
/// Pending or placeholder history must never stand in for the new selection.
pub fn complete_invoice_overview<'a>(
    current: Option<HistoryKey<'_>>,
    history: History<'a>,
    filters: &Filters<'_>,
) -> OverviewDecision<'a> {
    let Some(key) = current else {
        return OverviewDecision::Disabled;
    };
    let fallback = OverviewDecision::ReadSnapshot(key.viewer);
    // The browser's input and Zod limits count UTF-16 code units. Stop at
    // the first excess unit, before copying or lowercasing untrusted text.
    if filters.search.encode_utf16().nth(SEARCH_LIMIT).is_some()
        || filters.label.encode_utf16().nth(LABEL_LIMIT).is_some()
    {
        return fallback;
    }
    // ECMAScript trim includes BOM, but excludes Unicode NEXT LINE.
    let search = filters
        .search
        .trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
        .to_lowercase();
    let filtering = !search.is_empty()
        || filters.status.is_some()
        || filters.currency.is_some()
        || !filters.label.is_empty();
    match history {
        History::Pending | History::Placeholder if !filtering => OverviewDecision::AwaitHistory,
        History::Unfiltered([page])
            if page.key == key
                && !page.requested_with_cursor
                && !page.has_next_cursor
                && page.items.len() <= PAGE_LIMIT
                && calendar_deadline(key.today, 0).is_some()
                && (key.viewer.scope == Scope::All
                    || page.items.iter().all(|row| row.user_id == key.viewer.actor)) =>
        {
            let Some(overview) = summarize(page.items.iter().map(|row| row.invoice)) else {
                return fallback;
            };
            let visible = page
                .items
                .iter()
                .filter(|row| {
                    filters
                        .status
                        .is_none_or(|status| status == row.invoice.status)
                        && filters
                            .currency
                            .is_none_or(|currency| currency == row.invoice.currency)
                        && (filters.label.is_empty() || row.invoice.labels.contains(&filters.label))
                        && (search.is_empty()
                            || [row.number, row.user_name, row.note.unwrap_or("")]
                                .join(" ")
                                .to_lowercase()
                                .contains(&search))
                })
                .map(|row| row.invoice.id)
                .collect();
            OverviewDecision::Local { overview, visible }
        }
        _ => fallback,
    }
}

/// A stale read must neither publish results nor start another request. A
/// current, incomplete read may request the server's full scoped projection.
#[derive(Debug, Eq, PartialEq)]
pub enum SnapshotDecision<'a> {
    Discard,
    ReadServer(Viewer),
    Local(InvoiceOverview<'a>),
}

/// Recheck the live viewer after the initial invoice_records read. Pass None
/// after access is lost. For the same viewer, propagate RPC/abort errors via
/// Err and use invoice_history_overview only for unusable successful results.
pub fn snapshot_overview<'a, E>(
    current: Option<Viewer>,
    requested: Viewer,
    response: Result<RecordsSnapshot<'a>, E>,
) -> Result<SnapshotDecision<'a>, E> {
    if current != Some(requested) {
        return Ok(SnapshotDecision::Discard);
    }
    let page = response?;
    if page.viewer != requested {
        return Ok(SnapshotDecision::Discard);
    }
    let fallback = SnapshotDecision::ReadServer(requested);
    if page.query != RecordsQuery::Unpaged
        || page.requested_limit != SNAPSHOT_LIMIT
        || page.requested_with_cursor
        || page.exact_count != Some(page.items.len())
        || page.items.len() > SNAPSHOT_LIMIT
    {
        return Ok(fallback);
    }
    Ok(summarize(page.items.iter().copied()).map_or(fallback, SnapshotDecision::Local))
}

/// Accept exact, nonnegative decimal amounts from SQL. Extra fractional zeros
/// are harmless, but a sub-cent value cannot be rounded into a local overview.
pub(crate) fn invoice_cents(token: &str) -> Option<u64> {
    let (whole, fraction) = match token.split_once('.') {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (token, ""),
    };
    if whole.is_empty()
        || (whole.len() > 1 && whole.starts_with('0'))
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || fraction.bytes().skip(2).any(|b| b != b'0')
    {
        return None;
    }
    let mut digits = fraction.bytes();
    let tens = u64::from(digits.next().unwrap_or(b'0') - b'0');
    let ones = u64::from(digits.next().unwrap_or(b'0') - b'0');
    let cents = whole
        .parse::<u64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(tens * 10 + ones)?;
    if cents > MAX_SAFE_CENTS {
        return None;
    }
    // Browser compatibility check only. Distinct SQL decimals may parse to
    // the same JS Number. Reproduce invoiceCents for these nonnegative values
    // and require the rounded integer to agree with the exact source cents.
    // Every integer in the checked range is exactly representable in binary64.
    // Only the integer parsed above enters any monthly or lifetime arithmetic.
    let browser_amount = token.parse::<f64>().ok()?;
    let browser_cents = (browser_amount * 100.0).round();
    (browser_cents == cents as f64 && browser_cents / 100.0 == browser_amount).then_some(cents)
}

/// All additions, including totals across months, obey the browser's safe
/// integer bound. A failure discards the entire partial projection.
#[derive(Default)]
struct Amounts {
    invoiced: u64,
    paid: u64,
    outstanding: u64,
}

impl Amounts {
    fn add(&mut self, other: &Self) -> Option<()> {
        fn sum(a: u64, b: u64) -> Option<u64> {
            a.checked_add(b).filter(|v| *v <= MAX_SAFE_CENTS)
        }
        self.invoiced = sum(self.invoiced, other.invoiced)?;
        self.paid = sum(self.paid, other.paid)?;
        self.outstanding = sum(self.outstanding, other.outstanding)?;
        Some(())
    }

    fn display(&self, currency: Currency) -> CurrencyAmounts {
        let units = |cents: u64| format!("{}.{:02}", cents / 100, cents % 100);
        CurrencyAmounts {
            currency,
            invoiced: units(self.invoiced),
            paid: units(self.paid),
            outstanding: units(self.outstanding),
        }
    }
}

/// Outstanding is floored per invoice, so an overpayment cannot settle another
/// invoice. Rejected and cancelled invoices retain their recorded cash only.
fn summarize<'a>(rows: impl Iterator<Item = Invoice<'a>> + Clone) -> Option<InvoiceOverview<'a>> {
    let mut ids = BTreeSet::new();
    let mut overview = InvoiceOverview {
        labels: Vec::new(),
        totals: Vec::new(),
        months: Vec::new(),
    };
    // The four ASCII codes sort in this order in the existing DE/EN clients.
    for currency in [Currency::Aud, Currency::Chf, Currency::Eur, Currency::Usd] {
        let mut buckets = BTreeMap::<&str, Amounts>::new();
        for row in rows.clone().filter(|row| row.currency == currency) {
            if !ids.insert(row.id) {
                return None;
            }
            overview.labels.extend_from_slice(row.labels);
            if matches!(row.issued_on, "infinity" | "-infinity") {
                continue;
            }
            // dateOrdinal checks Date.UTC by round trip. Years 00..99 are
            // remapped to 1900..1999 there and must use the SQL fallback.
            calendar_deadline(row.issued_on, 0)?;
            if row.issued_on.starts_with("00") {
                return None;
            }
            let month = row.issued_on.get(..7)?;
            let total = invoice_cents(row.total_amount)?;
            let paid = invoice_cents(row.paid_amount)?;
            let invoiced = match row.status {
                InvoiceStatus::Cancelled | InvoiceStatus::Rejected => 0,
                InvoiceStatus::Submitted | InvoiceStatus::Approved | InvoiceStatus::Paid => total,
            };
            buckets.entry(month).or_default().add(&Amounts {
                invoiced,
                paid,
                outstanding: invoiced.saturating_sub(paid),
            })?;
        }
        if buckets.is_empty() {
            continue;
        }
        let mut total = Amounts::default();
        let skip = buckets.len().saturating_sub(TREND_MONTHS);
        for (index, (month, amounts)) in buckets.into_iter().enumerate() {
            total.add(&amounts)?;
            if index >= skip {
                overview.months.push(MonthAmounts {
                    month,
                    amounts: amounts.display(currency),
                });
            }
        }
        overview.totals.push(total.display(currency));
    }
    // JavaScript Array.sort() compares UTF-16 code units, including surrogate pairs.
    overview
        .labels
        .sort_unstable_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    overview.labels.dedup();
    Some(overview)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWER: Viewer = Viewer {
        actor: UserId::from_bytes([1; 16]),
        scope: Scope::Own,
    };
    const KEY: HistoryKey<'static> = HistoryKey {
        viewer: VIEWER,
        today: "2026-12-01",
    };
    const OTHER: UserId = UserId::from_bytes([2; 16]);

    /// Fictional RPC values. Both reads share the same seven summary fields.
    fn invoice(id: u8) -> Invoice<'static> {
        Invoice {
            id: InvoiceId([id; 16]),
            issued_on: "2026-11-01",
            currency: Currency::Eur,
            status: InvoiceStatus::Approved,
            labels: &[],
            total_amount: "100",
            paid_amount: "0",
        }
    }

    fn row(id: u8) -> HistoryRow<'static> {
        HistoryRow {
            invoice: invoice(id),
            user_id: VIEWER.actor,
            number: "INV-1",
            user_name: "Fictional lecturer",
            note: None,
        }
    }

    fn page<'a>(items: &'a [HistoryRow<'a>]) -> HistoryPage<'a> {
        HistoryPage {
            key: KEY,
            requested_with_cursor: false,
            has_next_cursor: false,
            items,
        }
    }

    fn records<'a>(items: &'a [Invoice<'a>]) -> RecordsSnapshot<'a> {
        RecordsSnapshot {
            viewer: VIEWER,
            query: RecordsQuery::Unpaged,
            requested_limit: SNAPSHOT_LIMIT,
            requested_with_cursor: false,
            exact_count: Some(items.len()),
            items,
        }
    }

    #[test]
    fn separates_currencies_keeps_inactive_cash_and_sorts_distinct_utf16_labels() {
        let rows = [
            Invoice {
                total_amount: "0.3",
                paid_amount: "0.1",
                labels: &["red", "green"],
                ..invoice(1)
            },
            Invoice {
                total_amount: "0.40",
                paid_amount: "0.20",
                labels: &["red"],
                ..invoice(2)
            },
            Invoice {
                total_amount: "500",
                paid_amount: "2",
                status: InvoiceStatus::Cancelled,
                labels: &["\u{e000}"],
                ..invoice(3)
            },
            Invoice {
                total_amount: "55",
                currency: Currency::Aud,
                status: InvoiceStatus::Rejected,
                labels: &["\u{10000}"],
                ..invoice(4)
            },
        ];
        let overview = summarize(rows.into_iter()).unwrap();
        assert_eq!(overview.labels, ["green", "red", "\u{10000}", "\u{e000}"]);
        assert_eq!(
            overview.totals,
            [
                CurrencyAmounts {
                    currency: Currency::Aud,
                    invoiced: "0.00".into(),
                    paid: "0.00".into(),
                    outstanding: "0.00".into()
                },
                CurrencyAmounts {
                    currency: Currency::Eur,
                    invoiced: "0.70".into(),
                    paid: "2.30".into(),
                    outstanding: "0.40".into()
                },
            ]
        );
        assert_eq!(overview.months[0].amounts, overview.totals[0]);
        assert_eq!(overview.months[1].amounts, overview.totals[1]);
    }

    #[test]
    fn floors_outstanding_per_invoice_and_keeps_all_months_in_totals() {
        let dates: Vec<_> = (2000..=2012)
            .rev()
            .map(|year| format!("{year}-01-01"))
            .collect();
        let mut rows: Vec<_> = (0_u8..)
            .zip(&dates)
            .map(|(id, date)| Invoice {
                issued_on: date,
                ..invoice(id)
            })
            .collect();
        rows.push(Invoice {
            issued_on: "2012-01-31",
            status: InvoiceStatus::Paid,
            paid_amount: "125.00",
            ..invoice(14)
        });
        rows.push(Invoice {
            issued_on: "1998-09-30",
            currency: Currency::Usd,
            status: InvoiceStatus::Submitted,
            ..invoice(15)
        });
        let overview = summarize(rows.into_iter()).unwrap();
        assert_eq!(overview.totals[0].invoiced, "1400.00");
        assert_eq!(overview.totals[0].outstanding, "1300.00");
        assert_eq!(overview.months.len(), 13);
        assert_eq!(overview.months[0].month, "2001-01");
        assert_eq!(overview.months[11].month, "2012-01");
        assert_eq!(overview.months[11].amounts.outstanding, "100.00");
        assert_eq!(overview.months[12].month, "1998-09");
        assert_eq!(overview.months[12].amounts.currency, Currency::Usd);
    }

    #[test]
    fn rejects_signed_imprecise_malformed_and_unsafe_amounts_before_projection() {
        for token in [
            "-1",
            "+1",
            "-0.01",
            "0.001",
            "0.",
            ".5",
            "00",
            "1,23",
            " 12",
            "1e2",
            "NaN",
            "90071992547409.92",
            "18446744073709551615",
            "999999999999999999999",
        ] {
            let invalid = Invoice {
                status: InvoiceStatus::Rejected,
                total_amount: token,
                ..invoice(1)
            };
            assert!(summarize([invalid].into_iter()).is_none(), "{token}");
            let invalid = Invoice {
                paid_amount: token,
                ..invoice(2)
            };
            assert!(summarize([invalid].into_iter()).is_none(), "{token}");
        }
        assert_eq!(invoice_cents("1.1600"), Some(116));
        assert_eq!(invoice_cents("90071992547409.91"), Some(MAX_SAFE_CENTS));
        let edge = Invoice {
            total_amount: "90071992547409.91",
            ..invoice(1)
        };
        for date in ["2026-11-01", "2026-12-01"] {
            let more = Invoice {
                issued_on: date,
                total_amount: "0.01",
                ..invoice(2)
            };
            assert!(summarize([edge, more].into_iter()).is_none());
        }
    }

    #[test]
    fn browser_cent_aliases_defer_to_sql_without_losing_the_exact_safe_edge() {
        assert_eq!(invoice_cents("90071992547409.90"), None);
        assert_eq!(invoice_cents("90071992547409.91"), Some(MAX_SAFE_CENTS));
        assert_eq!(invoice_cents("90071992547409.85"), None);
        assert_eq!(invoice_cents("0.29"), Some(29));
        let alias = Invoice {
            paid_amount: "90071992547409.90",
            ..invoice(1)
        };
        let items = [HistoryRow {
            invoice: alias,
            ..row(1)
        }];
        assert_eq!(
            complete_invoice_overview(
                Some(KEY),
                History::Unfiltered(&[page(&items)]),
                &Filters::default()
            ),
            OverviewDecision::ReadSnapshot(VIEWER)
        );
        assert_eq!(
            snapshot_overview::<()>(Some(VIEWER), VIEWER, Ok(records(&[alias]))),
            Ok(SnapshotDecision::ReadServer(VIEWER))
        );
    }

    #[test]
    fn checks_date_round_trip_duplicates_and_empty_history() {
        for date in ["infinity", "-infinity"] {
            let item = Invoice {
                issued_on: date,
                labels: &["Inherited"],
                ..invoice(1)
            };
            let report = summarize([item].into_iter()).unwrap();
            assert_eq!(report.labels, ["Inherited"]);
            assert!(report.months.is_empty() && report.totals.is_empty());
        }
        for date in ["0099-12-31", "2026-02-29", "2026-11-31", "2026-1-01"] {
            assert!(
                summarize(
                    [Invoice {
                        issued_on: date,
                        ..invoice(1)
                    }]
                    .into_iter()
                )
                .is_none()
            );
        }
        for date in ["0100-01-01", "2000-02-29", "9999-12-31"] {
            assert!(
                summarize(
                    [Invoice {
                        issued_on: date,
                        ..invoice(1)
                    }]
                    .into_iter()
                )
                .is_some()
            );
        }
        let duplicate = [
            invoice(1),
            Invoice {
                currency: Currency::Chf,
                ..invoice(1)
            },
        ];
        assert!(summarize(duplicate.into_iter()).is_none());
        assert_eq!(
            summarize([].into_iter()).unwrap(),
            InvoiceOverview {
                labels: vec![],
                totals: vec![],
                months: vec![],
            }
        );
    }

    #[test]
    fn binds_history_to_one_authorized_actor_scope_day_and_complete_first_page() {
        let ordinary = [row(1)];
        let foreign = [HistoryRow {
            user_id: OTHER,
            ..row(2)
        }];
        let oversized: Vec<_> = (0..41).map(row).collect();
        let normal = page(&ordinary);
        let all = HistoryKey {
            viewer: Viewer {
                scope: Scope::All,
                ..VIEWER
            },
            ..KEY
        };
        let switched = HistoryKey {
            viewer: Viewer {
                actor: OTHER,
                ..VIEWER
            },
            ..KEY
        };
        let fallback = OverviewDecision::ReadSnapshot(VIEWER);
        let filters = Filters::default();
        assert!(matches!(
            complete_invoice_overview(
                Some(KEY),
                History::Unfiltered(&[page(&oversized[..40])]),
                &filters
            ),
            OverviewDecision::Local { .. }
        ));
        for candidate in [
            HistoryPage {
                key: switched,
                ..normal
            },
            HistoryPage { key: all, ..normal },
            HistoryPage {
                key: HistoryKey {
                    today: "2026-12-02",
                    ..KEY
                },
                ..normal
            },
            HistoryPage {
                requested_with_cursor: true,
                ..normal
            },
            HistoryPage {
                has_next_cursor: true,
                ..normal
            },
            page(&foreign),
            page(&oversized),
        ] {
            assert_eq!(
                complete_invoice_overview(Some(KEY), History::Unfiltered(&[candidate]), &filters),
                fallback
            );
        }
        for history in [
            History::Unfiltered(&[]),
            History::Unfiltered(&[normal, normal]),
            History::Filtered,
            History::Failed,
        ] {
            assert_eq!(
                complete_invoice_overview(Some(KEY), history, &filters),
                fallback
            );
        }
        for history in [History::Pending, History::Placeholder] {
            assert_eq!(
                complete_invoice_overview(Some(KEY), history, &filters),
                OverviewDecision::AwaitHistory
            );
        }
        let authorized = [HistoryPage {
            key: all,
            ..page(&foreign)
        }];
        assert!(matches!(
            complete_invoice_overview(Some(all), History::Unfiltered(&authorized), &filters),
            OverviewDecision::Local { .. }
        ));
        assert_eq!(
            complete_invoice_overview(None, History::Unfiltered(&authorized), &filters),
            OverviewDecision::Disabled
        );
    }

    #[test]
    fn filter_caps_count_utf16_units_before_case_conversion() {
        let rows = [row(1)];
        let pages = [page(&rows)];
        let search = "\u{10000}".repeat(80);
        let label = "\u{10000}".repeat(25);
        let filters = Filters {
            search: &search,
            label: &label,
            ..Filters::default()
        };
        assert!(matches!(
            complete_invoice_overview(Some(KEY), History::Unfiltered(&pages), &filters),
            OverviewDecision::Local { .. }
        ));
        let excess_search = format!("{search}x");
        let excess_label = format!("{label}x");
        for invalid in [
            Filters {
                search: &excess_search,
                ..Filters::default()
            },
            Filters {
                label: &excess_label,
                ..Filters::default()
            },
        ] {
            assert_eq!(
                complete_invoice_overview(Some(KEY), History::Unfiltered(&pages), &invalid),
                OverviewDecision::ReadSnapshot(VIEWER)
            );
        }
    }

    #[test]
    fn filters_only_visible_history_after_validating_every_row() {
        let items = [
            HistoryRow {
                invoice: Invoice {
                    labels: &["red"],
                    ..invoice(1)
                },
                note: Some("Überprüfung"),
                ..row(1)
            },
            HistoryRow {
                invoice: Invoice {
                    labels: &["other"],
                    ..invoice(2)
                },
                ..row(2)
            },
        ];
        let pages = [page(&items)];
        let filters = Filters {
            search: "\u{feff}LECTURER ÜBER ",
            status: Some(InvoiceStatus::Approved),
            currency: Some(Currency::Eur),
            label: "red",
        };
        let OverviewDecision::Local { overview, visible } =
            complete_invoice_overview(Some(KEY), History::Unfiltered(&pages), &filters)
        else {
            panic!("expected local overview");
        };
        assert_eq!(visible, [invoice(1).id]);
        assert_eq!(overview.labels, ["other", "red"]);
        assert_eq!(overview.totals[0].invoiced, "200.00");
        assert_eq!(
            complete_invoice_overview(Some(KEY), History::Pending, &filters),
            OverviewDecision::ReadSnapshot(VIEWER)
        );
        let broken = [
            items[0],
            HistoryRow {
                invoice: Invoice {
                    paid_amount: "0.001",
                    ..invoice(2)
                },
                ..row(2)
            },
        ];
        assert_eq!(
            complete_invoice_overview(Some(KEY), History::Unfiltered(&[page(&broken)]), &filters),
            OverviewDecision::ReadSnapshot(VIEWER)
        );
    }

    /// The paged overload applies its LIMIT inside SQL, before PostgREST
    /// counts the response. A matching count of 250 can hide invoice 251.
    #[test]
    fn paged_sql_count_cannot_prove_a_complete_snapshot() {
        let ledger: Vec<_> = (0..=250_u128)
            .map(|id| Invoice {
                id: InvoiceId((0x76e94c94_b3fb_45b7_84c1_000000000000 | id).to_be_bytes()),
                ..invoice(1)
            })
            .collect();
        let sql_page_limit = 250;
        let paged = RecordsSnapshot {
            query: RecordsQuery::Paged,
            ..records(&ledger[..sql_page_limit])
        };
        assert_eq!(paged.exact_count, Some(250));
        assert_eq!(paged.requested_limit, 1_000);
        assert_eq!(
            snapshot_overview::<()>(Some(VIEWER), VIEWER, Ok(paged)),
            Ok(SnapshotDecision::ReadServer(VIEWER))
        );
        // The same 250 records are sufficient when the unpaged query's exact
        // count covers all authorised invoices for a smaller ledger.
        let complete = records(&ledger[..sql_page_limit]);
        let SnapshotDecision::Local(overview) =
            snapshot_overview::<()>(Some(VIEWER), VIEWER, Ok(complete)).unwrap()
        else {
            panic!("expected the complete unpaged ledger");
        };
        assert_eq!(overview.totals[0].invoiced, "25000.00");
    }

    #[test]
    fn snapshot_requires_exact_count_no_cursor_and_bounded_response() {
        let rows: Vec<_> = (0..=SNAPSHOT_LIMIT)
            .map(|id| Invoice {
                id: InvoiceId((id as u128).to_be_bytes()),
                ..invoice(1)
            })
            .collect();
        for size in [0, 41, 249, 250, SNAPSHOT_LIMIT] {
            let SnapshotDecision::Local(result) =
                snapshot_overview::<()>(Some(VIEWER), VIEWER, Ok(records(&rows[..size]))).unwrap()
            else {
                panic!("expected exact snapshot");
            };
            if size > 0 {
                assert_eq!(result.totals[0].invoiced, format!("{}00.00", size));
            } else {
                assert!(result.totals.is_empty());
            }
        }
        let capped = records(&rows[..40]);
        for candidate in [
            records(&rows),
            RecordsSnapshot {
                exact_count: Some(41),
                ..capped
            },
            RecordsSnapshot {
                exact_count: None,
                ..capped
            },
            RecordsSnapshot {
                requested_with_cursor: true,
                ..capped
            },
            RecordsSnapshot {
                requested_limit: 40,
                ..capped
            },
            records(&[invoice(1), invoice(1)]),
        ] {
            assert_eq!(
                snapshot_overview::<()>(Some(VIEWER), VIEWER, Ok(candidate)),
                Ok(SnapshotDecision::ReadServer(VIEWER))
            );
        }
        for error in ["aborted", "permission denied"] {
            assert_eq!(
                snapshot_overview(Some(VIEWER), VIEWER, Err(error)),
                Err(error)
            );
        }
    }

    #[test]
    fn revoked_or_switched_viewers_discard_stale_results_without_requesting_more() {
        let items = [invoice(1)];
        for current in [
            None,
            Some(Viewer {
                actor: OTHER,
                ..VIEWER
            }),
            Some(Viewer {
                scope: Scope::All,
                ..VIEWER
            }),
        ] {
            assert_eq!(
                snapshot_overview::<()>(current, VIEWER, Ok(records(&items))),
                Ok(SnapshotDecision::Discard)
            );
            assert_eq!(
                snapshot_overview(current, VIEWER, Err("stale read error")),
                Ok(SnapshotDecision::Discard)
            );
            if let Some(viewer) = current {
                let stale = RecordsSnapshot {
                    viewer,
                    ..records(&items)
                };
                assert_eq!(
                    snapshot_overview::<()>(Some(VIEWER), VIEWER, Ok(stale)),
                    Ok(SnapshotDecision::Discard)
                );
            }
        }
    }
}
