use super::super::{Scope, key_filter::Key};
use super::{compatibility, delivery, predicate};
use crate::invoice_repository::{
    builder::statement,
    dao_fixture::{self, Kind},
};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

async fn selected(
    db: &mut PgConnection,
    table: (&'static str, &'static str),
    filter: Expr,
) -> Vec<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("x", "id")).cast_as("text"))
            .from_as(table, "x")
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
async fn receipt_origins_keep_delivery_scope_and_guards() {
    let mut tx = dao_fixture::begin().await;
    let id = |n: u8| format!("00000000-0000-4000-8000-{n:012}");
    let job = id(1);
    let chat = id(2);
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
        "customer_order_receipts",
        &[
            ("id", Kind::Uuid),
            ("notification_id", Kind::Uuid),
            ("claim_id", Kind::Uuid),
            ("organisation_id", Kind::Uuid),
            ("request_id", Kind::Uuid),
            ("active", Kind::Boolean),
        ],
    )
    .await;
    for table in ["notification_email_outbox", "notification_push_outbox"] {
        dao_fixture::table(
            &mut tx,
            table,
            &[
                ("id", Kind::Uuid),
                ("notification_id", Kind::Uuid),
                ("active", Kind::Boolean),
            ],
        )
        .await;
    }
    for (table, n) in [("organisations", 3), ("job_claims", 4)] {
        dao_fixture::table(&mut tx, table, &[("id", Kind::Uuid)]).await;
        dao_fixture::row(&mut tx, table, &[("id", &id(n))]).await;
    }
    dao_fixture::table(
        &mut tx,
        "client_course_requests",
        &[("id", Kind::Uuid), ("job_id", Kind::Uuid)],
    )
    .await;
    dao_fixture::row(
        &mut tx,
        "client_course_requests",
        &[("id", &id(5)), ("job_id", &job)],
    )
    .await;
    for (n, kind, resource, active) in [
        (11, "course_offer_published", 1, "true"),
        (12, "chat_message", 2, "true"),
        (13, "order", 3, "true"),
        (14, "order", 4, "true"),
        (15, "order", 5, "true"),
        (16, "course_offer_published", 2, "true"),
        (17, "chat_message", 1, "true"),
        (18, "course_offer_published", 1, "false"),
    ] {
        dao_fixture::row(
            &mut tx,
            "notifications",
            &[
                ("id", &id(n)),
                ("kind", kind),
                ("resource_id", &id(resource)),
                ("active", active),
            ],
        )
        .await;
        for table in ["notification_email_outbox", "notification_push_outbox"] {
            dao_fixture::row(
                &mut tx,
                table,
                &[
                    ("id", &id(n)),
                    ("notification_id", &id(n)),
                    ("active", active),
                ],
            )
            .await;
        }
    }
    for (n, field, owner) in [
        (11, "claim_id", 9),
        (13, "organisation_id", 3),
        (14, "claim_id", 4),
        (15, "request_id", 5),
        (16, "claim_id", 3),
        (17, "request_id", 9),
    ] {
        dao_fixture::row(
            &mut tx,
            "customer_order_receipts",
            &[
                ("id", &id(n)),
                ("notification_id", &id(n)),
                (field, &id(owner)),
                ("active", "true"),
            ],
        )
        .await;
    }
    let rule = format!(
        "x.kind='course_offer_published' and x.resource_id='{job}'::uuid or (x.kind='chat_message' and x.resource_id=any('{{{chat}}}'::uuid[]))"
    );
    let mut scope = Scope::default();
    scope.add("public.notifications", &rule);
    scope.add("public.organisations", Key::Id.one(&id(3)));
    scope.add("public.job_claims", Key::Id.one(&id(4)));
    scope.add("private.client_course_requests", Key::Job.one(&job));
    for table in [
        "private.notification_email_outbox",
        "private.notification_push_outbox",
    ] {
        scope.add(table, delivery::outbox(&rule));
    }
    scope.merge();
    scope.receipts();
    for (schema, table, expected) in [
        ("public", "notifications", vec![11, 12, 13, 14, 15]),
        ("private", "customer_order_receipts", vec![11, 13, 14, 15]),
        (
            "private",
            "notification_email_outbox",
            vec![11, 12, 13, 14, 15],
        ),
        ("private", "notification_push_outbox", vec![11, 12]),
    ] {
        let input = scope.selector(&format!("{schema}.{table}")).unwrap();
        assert!(delivery::lower(&input).unwrap().is_some(), "{input}");
        let typed = selected(&mut tx, (schema, table), predicate(&input).unwrap()).await;
        let old = selected(&mut tx, (schema, table), compatibility(&input).unwrap()).await;
        assert_eq!(typed, old, "{table}");
        assert_eq!(
            typed,
            expected.into_iter().map(id).collect::<Vec<_>>(),
            "{table}"
        );
    }
}

#[test]
fn incomplete_delivery_groups_never_lose_a_guard() {
    let job = "00000000-0000-4000-8000-000000000033";
    let rule = format!("x.kind='course_offer_published' and x.resource_id='{job}'::uuid");
    let outbox = delivery::outbox(&rule);
    assert_eq!(
        outbox,
        format!(
            "x.notification_id in(select notice.id from public.notifications notice where notice.kind='course_offer_published' and notice.resource_id='{job}'::uuid)"
        )
    );
    let mut scope = Scope::default();
    scope.add("public.notifications", &rule);
    scope.receipts();
    let receipts = scope.selector("private.customer_order_receipts").unwrap();
    assert_eq!(
        receipts,
        format!(
            "((x.notification_id in (select receipt.notification_id from private.customer_order_receipts receipt where receipt.notification_id in (select receipt_origin.id from public.notifications receipt_origin where (receipt_origin.kind='course_offer_published' and receipt_origin.resource_id='{job}'::uuid)))))"
        )
    );
    for input in [
        format!("{rule} or x.active"),
        format!("({rule}) and x.active"),
        format!("{rule} or or {rule}"),
        format!("({outbox}"),
        receipts.replace("receipt.notification_id in", "receipt.claim_id in"),
        outbox.replace("notice.kind", "x.kind"),
    ] {
        assert!(delivery::lower(&input).unwrap().is_none(), "{input}");
    }
}
