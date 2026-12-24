use super::{appeal, compatibility, predicate};
use crate::invoice_repository::{
    builder::statement,
    dao_fixture::{self, Kind},
};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

async fn selected(
    db: &mut PgConnection,
    schema: &'static str,
    table: &'static str,
    filter: Expr,
) -> Vec<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("x", "id")).cast_as("text"))
            .from_as((schema, table), "x")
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
async fn job_appeal_selectors_keep_claim_and_notification_scope() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "job_claims",
        &[("id", Kind::Uuid), ("job_id", Kind::Uuid)],
    )
    .await;
    dao_fixture::table(
        &mut tx,
        "assignment_removal_appeals",
        &[
            ("id", Kind::Uuid),
            ("claim_id", Kind::Uuid),
            ("active", Kind::Boolean),
        ],
    )
    .await;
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
        "notification_email_outbox",
        &[
            ("id", Kind::Uuid),
            ("notification_id", Kind::Uuid),
            ("active", Kind::Boolean),
        ],
    )
    .await;
    dao_fixture::table(
        &mut tx,
        "notification_push_outbox",
        &[
            ("id", Kind::Uuid),
            ("notification_id", Kind::Uuid),
            ("active", Kind::Boolean),
        ],
    )
    .await;
    let id = |n: u8| format!("00000000-0000-4000-8000-{n:012}");
    let job = id(1);
    let other_job = id(2);
    let claim = id(11);
    let foreign_claim = id(12);
    for (claim_id, job_id) in [
        (claim.as_str(), job.as_str()),
        (foreign_claim.as_str(), other_job.as_str()),
    ] {
        dao_fixture::row(
            &mut tx,
            "job_claims",
            &[("id", claim_id), ("job_id", job_id)],
        )
        .await;
    }
    for (n, claim_id, active) in [
        (21, Some(claim.as_str()), "true"),
        (22, Some(foreign_claim.as_str()), "true"),
        (23, None, "true"),
        (24, Some(claim.as_str()), "false"),
    ] {
        let mut fields = vec![("id", id(n)), ("active", active.to_owned())];
        if let Some(value) = claim_id {
            fields.push(("claim_id", value.to_owned()));
        }
        let values: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        dao_fixture::row(&mut tx, "assignment_removal_appeals", &values).await;
    }
    for (n, kind, resource, active) in [
        (
            31,
            "course_assignment_removal_appeal",
            Some(claim.as_str()),
            "true",
        ),
        (32, "other_kind", Some(claim.as_str()), "true"),
        (
            33,
            "course_assignment_removal_appeal",
            Some(foreign_claim.as_str()),
            "true",
        ),
        (34, "course_assignment_removal_appeal", None, "true"),
    ] {
        let mut fields = vec![
            ("id", id(n)),
            ("kind", kind.to_owned()),
            ("active", active.to_owned()),
        ];
        if let Some(value) = resource {
            fields.push(("resource_id", value.to_owned()));
        }
        let values: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        dao_fixture::row(&mut tx, "notifications", &values).await;
    }
    for (table, offset) in [
        ("notification_email_outbox", 40),
        ("notification_push_outbox", 50),
    ] {
        for (index, notification, active) in [
            (1, Some(31), "true"),
            (2, Some(32), "true"),
            (3, Some(33), "true"),
            (4, Some(34), "true"),
            (5, None, "true"),
            (6, Some(31), "false"),
        ] {
            let row_id = id(offset + index);
            let notification = notification.map(id);
            let mut fields = vec![("id", row_id.as_str()), ("active", active)];
            if let Some(value) = notification.as_deref() {
                fields.push(("notification_id", value));
            }
            dao_fixture::row(&mut tx, table, &fields).await;
        }
    }

    let claims = format!("in(select id from public.job_claims where job_id='{job}'::uuid)");
    let appeal_rule = format!("x.claim_id {claims}");
    let notice_rule = format!("kind='course_assignment_removal_appeal' and resource_id {claims}");
    let outbox_rule =
        format!("x.notification_id in(select id from public.notifications where {notice_rule})");
    assert_eq!(appeal::Link::Appeal.fingerprint(&job), appeal_rule);
    assert_eq!(appeal::Link::Notice.fingerprint(&job), notice_rule);
    assert_eq!(appeal::Link::Outbox.fingerprint(&job), outbox_rule);
    let direct = format!("kind='course_assignment_removal_appeal' and resource_id='{claim}'::uuid");
    let queue =
        format!("x.notification_id in (select id from public.notifications where {direct})");
    assert_eq!(appeal::Link::ClaimNotice.fingerprint(&claim), direct);
    assert_eq!(appeal::Link::ClaimOutbox.fingerprint(&claim), queue);
    let cases = [
        ("public", "notifications", direct, vec![id(31)]),
        (
            "private",
            "notification_email_outbox",
            queue.clone(),
            vec![id(41)],
        ),
        ("private", "notification_push_outbox", queue, vec![id(51)]),
        (
            "private",
            "assignment_removal_appeals",
            appeal_rule,
            vec![id(21)],
        ),
        ("public", "notifications", notice_rule, vec![id(31)]),
        (
            "private",
            "notification_email_outbox",
            outbox_rule.clone(),
            vec![id(41)],
        ),
        (
            "private",
            "notification_push_outbox",
            outbox_rule,
            vec![id(51)],
        ),
    ];
    for (schema, table, fingerprint, expected) in cases {
        let input = format!("(({fingerprint}))");
        assert!(
            appeal::lower(&fingerprint).unwrap().is_some(),
            "{fingerprint}"
        );
        assert!(appeal::lower(&input).unwrap().is_some(), "{input}");
        let typed = selected(&mut tx, schema, table, predicate(&input).unwrap()).await;
        let old = selected(&mut tx, schema, table, compatibility(&input).unwrap()).await;
        assert_eq!(typed, old, "{input}");
        assert_eq!(typed, expected, "{input}");
    }
}
