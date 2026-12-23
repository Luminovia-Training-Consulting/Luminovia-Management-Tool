use super::{compatibility, notice, predicate};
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
            .from_as(("private", "selector_notice_fixture"), "x")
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
async fn job_notification_arms_preserve_each_resource_kind_and_active_guard() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "selector_notice_fixture",
        &[
            ("id", Kind::Uuid),
            ("kind", Kind::Text),
            ("resource_id", Kind::Uuid),
            ("active", Kind::Boolean),
        ],
    )
    .await;
    let id = |n: u8| format!("00000000-0000-4000-8000-{n:012}");
    let mut next = 20;
    for (resource, rule, labels) in [
        (id(1), format!("x.kind='course_offer_published' and x.resource_id='{}'::uuid", id(1)), &["course_offer_published"][..]),
        (id(2), format!("x.resource_id='{}'::uuid and x.kind in('job_matching','job_reopened','job_waitlist_available')", id(2)), &["job_matching", "job_reopened", "job_waitlist_available"]),
        (id(3), format!("x.kind='chat_message' and x.resource_id=any('{{{}}}'::uuid[])", id(3)), &["chat_message"]),
        (id(4), format!("x.kind in ('claim_confirmed', 'claim_cancelled', 'customer_order_lecturer_confirmed') and x.resource_id=any('{{{}}}'::uuid[])", id(4)), &["claim_confirmed", "claim_cancelled", "customer_order_lecturer_confirmed"]),
        (id(5), format!("x.kind='session_reminder' and x.resource_id=any('{{{}}}'::uuid[])", id(5)), &["session_reminder"]),
        (id(6), format!("x.kind in ('assignment_withdrawal_requested', 'assignment_withdrawal_withdrawn', 'assignment_withdrawal_approved', 'assignment_withdrawal_rejected')
          and x.resource_id=any('{{{}}}'::uuid[])", id(6)), &["assignment_withdrawal_requested", "assignment_withdrawal_withdrawn", "assignment_withdrawal_approved", "assignment_withdrawal_rejected"]),
        (id(7), format!("x.kind in ('substitution_proposed', 'substitution_closed') and x.resource_id=any('{{{}}}'::uuid[])", id(7)), &["substitution_proposed", "substitution_closed"]),
        (id(8), format!("x.kind in ('replacement_available', 'replacement_completed') and x.resource_id=any('{{{}}}'::uuid[])", id(8)), &["replacement_available", "replacement_completed"]),
        (id(9), format!("x.kind='invoice_submitted' and x.resource_id=any('{{{}}}'::uuid[])", id(9)), &["invoice_submitted"]),
    ] {
        let mut expected = Vec::new();
        for (kind, key, active, matches) in labels.iter().map(|&kind| (kind, Some(resource.clone()), "true", true)).chain([
            ("unrelated", Some(resource.clone()), "true", false),
            (labels[0], Some(id(1)), "false", false),
            (labels[0], Some(resource.clone()), "false", false),
            (labels[0], Some(id(99)), "true", false),
            (labels[0], None, "true", false),
        ]) {
            let row_id = id(next);
            next += 1;
            let mut fields = vec![("id", row_id.as_str()), ("kind", kind), ("active", active)];
            if let Some(key) = key.as_deref() {
                fields.push(("resource_id", key));
            }
            dao_fixture::row(&mut tx, "selector_notice_fixture", &fields).await;
            if matches {
                expected.push(row_id);
            }
        }
        let arm = notice::lower(&rule).unwrap().expect("expected exact arm");
        let typed = selected(&mut tx, predicate(&rule).unwrap()).await;
        let old = selected(&mut tx, compatibility(&rule).unwrap()).await;
        assert_eq!(selected(&mut tx, arm).await, expected, "{rule}");
        assert_eq!(typed, old, "{rule}");
        assert_eq!(typed, expected, "{rule}");
    }
}
