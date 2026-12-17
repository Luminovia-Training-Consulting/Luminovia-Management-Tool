//! Delivery evidence history, with private notes withheld from observers.
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};

fn owns_or_manages() -> Expr {
    Expr::col(("r", "own")).or(Expr::col(("r", "manager")))
}

fn private_note(alias: &'static str, field: &'static str) -> Expr {
    Expr::case(owns_or_manages(), Expr::col((alias, field))).into()
}

pub(super) fn evidence_submissions() -> SelectStatement {
    Query::select()
        .columns([
            ("v", "id"),
            ("v", "session_id"),
            ("v", "revision"),
            ("v", "outcome"),
            ("v", "actual_start"),
            ("v", "actual_end"),
            ("v", "time_zone"),
            ("v", "scheduled_start"),
            ("v", "scheduled_end"),
            ("v", "created_at"),
        ])
        .expr_as(private_note("v", "notes"), "notes")
        .expr_as(private_note("v", "correction_reason"), "correction_reason")
        .from_as(("private", "delivery_submissions"), "v")
        .join_as(
            InnerJoin,
            ("private", "evidence_sessions"),
            "r",
            Expr::col(("r", "id")).equals(("v", "session_id")),
        )
        .and_where(
            owns_or_manages().or(Expr::col(("r", "latest_submission_id")).equals(("v", "id"))),
        )
        .take()
}

pub(super) fn evidence_events() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "session_id"),
            ("e", "submission_id"),
            ("e", "action"),
            ("e", "created_at"),
        ])
        .expr_as(private_note("e", "note"), "note")
        .from_as(("private", "delivery_events"), "e")
        .join_as(
            InnerJoin,
            ("private", "evidence_sessions"),
            "r",
            Expr::col(("r", "id")).equals(("e", "session_id")),
        )
        .and_where(
            owns_or_manages()
                .or(Expr::col(("e", "action")).is_in(["confirmed", "customer_confirmed"])),
        )
        .take()
}

#[test]
fn evidence_history_withholds_notes_and_correction_reason_by_case() {
    use sea_query::PostgresQueryBuilder;
    let submissions = evidence_submissions().to_string(PostgresQueryBuilder);
    let events = evidence_events().to_string(PostgresQueryBuilder);
    for (query, alias, field) in [
        (&submissions, "v", "notes"),
        (&submissions, "v", "correction_reason"),
        (&events, "e", "note"),
    ] {
        let guard =
            format!(r#"CASE WHEN ("r"."own" OR "r"."manager") THEN "{alias}"."{field}" END"#);
        assert!(query.contains(&guard), "{query}");
    }
    assert!(submissions.contains(r#""r"."latest_submission_id" = "v"."id""#));
    assert!(events.contains("'confirmed', 'customer_confirmed'"));
}
