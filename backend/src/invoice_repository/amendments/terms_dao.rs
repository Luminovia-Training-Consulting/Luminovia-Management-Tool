//! Pair claim IDs and selected revisions before reading signed payloads.
//! Keep the reader allowlist tied to exactly the same builders.
use super::{PgConnection, PgRow, Result, TermsFor, Versions};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use std::sync::LazyLock;
#[derive(Clone, Copy)]
pub(super) enum Payload {
    Amounts,
    Correction,
    Change,
    Series,
    Submission,
}
fn heads(edit: TermsFor<'_>) -> (Payload, SelectStatement) {
    let mut q = Query::select();
    q.expr(text("id")).column("version").limit(50001);
    let payload = match edit {
        TermsFor::Correction => {
            // Limit claims, not revisions. Two revisions of one claim must never
            // be mistaken for two confirmed lecturers.
            let first_two = Query::select()
                .column("id")
                .from(("private", "correction_claim_index"))
                .order_by("id", Order::Asc)
                .limit(2)
                .take();
            q.from(("private", "correction_versions"))
                .and_where(Expr::col("id").in_subquery(first_two));
            Payload::Correction
        }
        TermsFor::Change(keys) => {
            q.from(("private", "change_versions"))
                .and_where(uuid_set("id", keys));
            Payload::Change
        }
        TermsFor::Series(keys) => {
            q.from(("private", "series_versions"))
                .and_where(uuid_set("id", keys));
            Payload::Series
        }
        TermsFor::Submission(keys) => {
            q.from(("private", "series_versions"))
                .and_where(Expr::col("mine"))
                .and_where(uuid_set("id", keys));
            Payload::Submission
        }
    };
    (payload, q)
}
pub(super) async fn latest(
    db: &mut PgConnection,
    edit: TermsFor<'_>,
) -> Result<(Payload, Versions)> {
    let (payload, q) = heads(edit);
    let limit = if matches!(payload, Payload::Correction) {
        2
    } else {
        super::super::MAX_PAYMENTS
    };
    let (s, a) = statement(&q);
    let versions = super::reduce(db, sqlx::query_with(s, a), limit).await?;
    Ok((payload, versions))
}
fn picked(payload: Payload, versions: &Versions) -> SelectStatement {
    let (keys, numbers): (Vec<_>, Vec<_>) = versions
        .iter()
        .map(|(key, n)| (key.clone(), n.map(|v| v.to_string()).unwrap_or_default()))
        .unzip();
    // The parallel unnest keeps null revisions in place. Empty is distinct
    // from every possible integer representation, including version zero.
    let pairs = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(keys).cast_as("text[]").cast_as("uuid[]")),
            "claim_key",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(numbers).cast_as("text[]")),
            "revision_text",
        )
        .take();
    let revision = Expr::from(
        Func::cust("nullif")
            .arg(Expr::col(("p", "revision_text")))
            .arg(""),
    )
    .cast_as("integer");
    let mut q = Query::select();
    let (source, limit) = match payload {
        Payload::Amounts => {
            q.from_as(("private", "discovery_owned_amounts"), "a")
                .expr_as(text("id"), "id")
                .expr_as(text("job_id"), "job_id")
                .columns(["title", "company_internal"])
                .expr_as(text("total_amount"), "total_amount")
                .columns(["currency", "revised", "revised_currency"])
                .order_by(("a", "job_id"), Order::Asc)
                .order_by(("a", "id"), Order::Asc);
            ("a", 251)
        }
        Payload::Correction => {
            q.from_as(("private", "correction_terms_v2"), "c");
            for f in [
                "id",
                "lecturer_id",
                "amount",
                "total_amount",
                "contract_id",
                "gross_amount",
                "gross_total_amount",
                "organisation_id",
                "accepted",
            ] {
                q.expr_as(text(f), f);
            }
            q.columns([
                "own",
                "terms",
                "rate_unit",
                "currency",
                "ledger",
                "ledger_currency",
                "version",
                "invoiced",
                "under_review",
                "billed",
                "reserved",
            ])
            .order_by(("c", "id"), Order::Asc);
            ("c", 2)
        }
        Payload::Change => {
            q.from_as(("private", "change_source_v4"), "c");
            for f in [
                "id",
                "job_id",
                "lecturer_id",
                "course_run_id",
                "claim_status",
                "job_status",
                "amount",
                "total_amount",
                "accepted",
                "gross_amount",
                "gross_total_amount",
                "ledger_company",
                "run_company",
            ] {
                q.expr_as(text(f), f);
            }
            q.expr_as(Expr::col("capacity").cast_as("integer"), "capacity")
                .columns([
                    "staff",
                    "commissioned",
                    "title",
                    "time_zone",
                    "delivery_type",
                    "location",
                    "description",
                    "lifecycle_version",
                    "company_internal",
                    "currency",
                    "rate_unit",
                    "terms",
                    "display_name",
                    "version",
                    "effective_rate",
                    "effective_total",
                    "requires_contract",
                    "teacher",
                    "replacement",
                    "released",
                    "submitted",
                    "readiness_version",
                    "meeting_url",
                    "gross_currency",
                    "disclosed",
                    "sibling",
                    "invoiced",
                    "billed",
                    "under_review",
                    "reserved",
                    "requested",
                    "request_kind_matches",
                    "request_run_matches",
                    "evidence",
                ]);
            ("c", 50001)
        }
        Payload::Series => {
            q.from_as(("private", "series_terms"), "c");
            for f in [
                "id",
                "total_amount",
                "contract_id",
                "created_at",
                "amendment",
            ] {
                q.expr_as(text(f), f);
            }
            q.columns([
                "title",
                "status",
                "currency",
                "mine",
                "company_internal",
                "invoiced",
                "amended",
            ]);
            for (table, closed, label) in [
                ("series_exceptions", "revoked_at", "exception"),
                ("series_corrections", "withdrawn_at", "correction"),
            ] {
                let present = Query::select()
                    .expr(Expr::val(1))
                    .from(("private", table))
                    .and_where(Expr::col("claim_id").equals(("c", "id")))
                    .and_where(Expr::col(closed).is_null())
                    .take();
                q.expr_as(Expr::exists(present), label);
            }
            ("c", 50001)
        }
        Payload::Submission => {
            q.from_as(("private", "case_claims"), "c")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "series_terms"),
                    "s",
                    Expr::col(("s", "id")).equals(("c", "id")),
                )
                .and_where(Expr::col(("c", "mine")))
                .order_by(("c", "id"), Order::Asc);
            for (alias, field) in [
                ("c", "id"),
                ("c", "job_id"),
                ("s", "currency"),
                ("s", "total_amount"),
                ("s", "amendment"),
            ] {
                q.expr_as(Expr::col((alias, field)).cast_as("text"), field);
            }
            q.columns([
                ("c", "status"),
                ("c", "invoiced"),
                ("c", "company_internal"),
                ("s", "amended"),
            ]);
            ("s", 50001)
        }
    };
    let version = Expr::col((source, "version"));
    let matches = version
        .clone()
        .eq(revision.clone())
        .or(version.is_null().and(revision.is_null()));
    q.join_subquery(
        JoinType::InnerJoin,
        pairs,
        "p",
        Expr::col((source, "id"))
            .equals(("p", "claim_key"))
            .and(matches),
    )
    .limit(limit);
    q
}
pub(super) async fn read(
    db: &mut PgConnection,
    payload: Payload,
    versions: &Versions,
) -> Result<Vec<PgRow>> {
    let (s, a) = statement(&picked(payload, versions));
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) fn allowed(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 9]> = LazyLock::new(|| {
        let empty = Versions::new();
        [
            heads(TermsFor::Series(&[])).1,
            heads(TermsFor::Submission(&[])).1,
            picked(Payload::Series, &empty),
            picked(Payload::Submission, &empty),
            heads(TermsFor::Correction).1,
            picked(Payload::Correction, &empty),
            heads(TermsFor::Change(&[])).1,
            picked(Payload::Change, &empty),
            picked(Payload::Amounts, &empty),
        ]
        .map(|q| statement(&q).0.0)
    });
    use super::legacy_signatures as old;
    static LIST: LazyLock<[&str; 18]> = LazyLock::new(|| {
        [
            old::SERIES_VERSIONS,
            &SQL[0],
            old::SUBMISSION_VERSIONS,
            &SQL[1],
            old::SERIES,
            &SQL[2],
            old::SUBMISSION,
            &SQL[3],
            old::CORRECTION_VERSIONS,
            &SQL[4],
            old::CORRECTION,
            &SQL[5],
            old::CHANGE_VERSIONS,
            &SQL[6],
            old::CHANGE,
            &SQL[7],
            old::AMOUNTS,
            &SQL[8],
        ]
    });
    match view {
        "series_versions" => &LIST[..4],
        "series_terms" => &LIST[4..8],
        "correction_versions" => &LIST[8..10],
        "correction_terms_v2" => &LIST[10..12],
        "change_versions" => &LIST[12..14],
        "change_source_v4" => &LIST[14..16],
        "discovery_owned_amounts" => &LIST[16..],
        _ => &[],
    }
}
