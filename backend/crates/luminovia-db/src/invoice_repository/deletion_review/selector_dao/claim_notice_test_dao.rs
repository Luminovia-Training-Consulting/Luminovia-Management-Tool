use super::{claim_notice, compatibility, predicate};
use crate::invoice_repository::{
    builder::statement,
    dao_fixture::{self, Kind},
};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

async fn selected(db: &mut PgConnection, filter: Expr) -> Vec<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("x", "id")).cast_as("text"))
            .from_as(("public", "notifications"), "x")
            .and_where(filter)
            .and_where(Expr::col(("x", "active")).eq(true))
            .order_by(("x", "id"), Order::Asc),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_all(db)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn claim_notification_fingerprint_includes_only_its_sessions() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "notifications",
        &[
            ("id", Kind::Uuid),
            ("kind", Kind::Text),
            ("resource_id", Kind::Uuid),
            ("active", Kind::Boolean),
        ],
    )
    .await;
    dao_fixture::table(
        &mut tx,
        "assignment_sessions",
        &[("id", Kind::Uuid), ("claim_id", Kind::Uuid)],
    )
    .await;
    let id = |n: u8| format!("00000000-0000-4000-8000-{n:012}");
    let claim = id(1);
    let other_claim = id(2);
    let session = id(11);
    let foreign_session = id(12);
    dao_fixture::row(
        &mut tx,
        "assignment_sessions",
        &[("id", session.as_str()), ("claim_id", claim.as_str())],
    )
    .await;
    dao_fixture::row(
        &mut tx,
        "assignment_sessions",
        &[
            ("id", foreign_session.as_str()),
            ("claim_id", other_claim.as_str()),
        ],
    )
    .await;
    let rows = [
        (21, "claim_confirmed", claim.as_str(), "true"),
        (22, "claim_cancelled", claim.as_str(), "true"),
        (23, "session_reminder", session.as_str(), "true"),
        (24, "session_reminder", foreign_session.as_str(), "true"),
        (25, "claim_confirmed", other_claim.as_str(), "true"),
        (26, "other_kind", claim.as_str(), "true"),
        (27, "session_reminder", session.as_str(), "false"),
        (29, "session_reminder", claim.as_str(), "true"),
        (30, "claim_confirmed", session.as_str(), "true"),
    ];
    for (n, kind, resource, active) in rows {
        dao_fixture::row(
            &mut tx,
            "notifications",
            &[
                ("id", &id(n)),
                ("kind", kind),
                ("resource_id", resource),
                ("active", active),
            ],
        )
        .await;
    }
    dao_fixture::row(
        &mut tx,
        "notifications",
        &[
            ("id", &id(28)),
            ("kind", "session_reminder"),
            ("active", "true"),
        ],
    )
    .await;
    let fingerprint = claim_notice::fingerprint(&claim);
    let direct = format!(
        "x.resource_id='{claim}'::uuid and x.kind in('claim_confirmed','claim_cancelled','customer_order_lecturer_confirmed')"
    );
    let reminder = format!(
        "x.kind='session_reminder' and x.resource_id in(select id from public.assignment_sessions where claim_id='{claim}'::uuid)"
    );
    assert_eq!(fingerprint, format!("({direct}) or ({reminder})"));
    for (input, expected) in [(direct, vec![id(21), id(22)]), (reminder, vec![id(23)])] {
        let typed = selected(&mut tx, claim_notice::arm(&input).unwrap().unwrap()).await;
        let old = selected(&mut tx, compatibility(&input).unwrap()).await;
        assert_eq!(typed, old);
        assert_eq!(typed, expected);
    }
    let input = format!("(({fingerprint}))");
    assert!(claim_notice::lower(&input).unwrap().is_some(), "{input}");
    let typed = selected(&mut tx, predicate(&input).unwrap()).await;
    let old = selected(&mut tx, compatibility(&input).unwrap()).await;
    assert_eq!(typed, old);
    assert_eq!(typed, [id(21), id(22), id(23)]);
}

#[test]
fn merged_claim_receipts_keep_typed_notification_and_outbox_paths() {
    use super::super::key_filter::Key;
    use super::{Scope, appeal::Link, delivery};
    let claim = "00000000-0000-4000-8000-000000000033";
    let mut scope = Scope::default();
    scope.add("public.job_claims", Key::Id.one(claim));
    scope.add("public.notifications", claim_notice::fingerprint(claim));
    scope.add("public.notifications", Link::ClaimNotice.fingerprint(claim));
    scope.add(
        "private.notification_email_outbox",
        Link::ClaimOutbox.fingerprint(claim),
    );
    scope.receipts();
    for table in [
        "public.notifications",
        "private.notification_email_outbox",
        "private.customer_order_receipts",
    ] {
        let rule = scope.selector(table).unwrap();
        assert!(delivery::lower(&rule).unwrap().is_some(), "{rule}");
        assert!(
            delivery::lower(&rule.replace("session_reminder", "other_kind"))
                .unwrap()
                .is_none()
        );
    }
}
