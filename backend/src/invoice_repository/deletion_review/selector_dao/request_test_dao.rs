use super::{compatibility, predicate, request};
use crate::invoice_repository::{
    builder::statement,
    dao_fixture::{self, Kind},
};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

async fn selected(db: &mut PgConnection, table: &'static str, filter: Expr) -> Vec<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("x", "id")).cast_as("text"))
            .from_as(("private", table), "x")
            .and_where(filter)
            .and_where(Expr::col(("x", "active")).eq(true))
            .order_by(("x", "id"), Order::Asc),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_all(db)
        .await
        .unwrap()
}

async fn compare(db: &mut PgConnection, table: &'static str, input: &str, expected: &[String]) {
    assert!(request::lower(input).unwrap().is_some(), "{input}");
    let typed = selected(db, table, predicate(input).unwrap()).await;
    let old = selected(db, table, compatibility(input).unwrap()).await;
    assert_eq!(typed, old, "{input}");
    assert_eq!(typed, expected, "{input}");
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn lifecycle_and_replacement_request_keys_keep_exact_ownership() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "job_lifecycle_requests",
        &[
            ("id", Kind::Uuid),
            ("result", Kind::Uuid),
            ("payload", Kind::Json),
            ("active", Kind::Boolean),
        ],
    )
    .await;
    dao_fixture::table(
        &mut tx,
        "replacement_requests",
        &[
            ("id", Kind::Uuid),
            ("result", Kind::Json),
            ("payload", Kind::Json),
            ("active", Kind::Boolean),
        ],
    )
    .await;
    let id = |n: u8| format!("00000000-0000-4000-8000-{n:012}");
    let job = "aaaaaaaa-0000-4000-8000-000000000001";
    let claim = "bbbbbbbb-0000-4000-8000-000000000011";
    let foreign = "cccccccc-0000-4000-8000-000000000013";

    let field = |key: &str, value: &str| serde_json::json!({key: value}).to_string();
    let lifecycle = [
        (21, Some(job), None, true),
        (22, None, Some(field("job_id", job)), true),
        (23, Some(claim), None, true),
        (24, None, Some(field("claim_id", claim)), true),
        (25, None, Some(field("claim_id", job)), true),
        (26, None, Some(field("job_id", claim)), true),
        (27, Some(foreign), Some(field("job_id", foreign)), true),
        (28, None, None, true),
        (29, Some(job), None, false),
        (30, None, Some(field("job_id", &job.to_uppercase())), true),
        (
            31,
            None,
            Some(r#"{"job_id":null,"claim_id":null}"#.to_owned()),
            true,
        ),
    ];
    for (n, result, payload, active) in lifecycle {
        let row_id = id(n);
        let mut fields = vec![
            ("id", row_id.as_str()),
            ("active", if active { "true" } else { "false" }),
        ];
        if let Some(value) = result {
            fields.push(("result", value));
        }
        if let Some(value) = payload.as_deref() {
            fields.push(("payload", value));
        }
        dao_fixture::row(&mut tx, "job_lifecycle_requests", &fields).await;
    }

    let job_rule = format!("x.result='{job}'::uuid or x.payload->>'job_id'='{job}'");
    let claim_rule = format!("x.result='{claim}'::uuid or x.payload->>'claim_id'='{claim}'");
    assert_eq!(request::Owner::Job.fingerprint(job), job_rule);
    assert_eq!(request::Owner::Claim.fingerprint(claim), claim_rule);
    for (input, expected) in [
        (format!("(({job_rule}))"), vec![id(21), id(22)]),
        (format!("(({claim_rule}))"), vec![id(23), id(24)]),
        (
            format!("(({job_rule}) or ({claim_rule}))"),
            vec![id(21), id(22), id(23), id(24)],
        ),
    ] {
        compare(&mut tx, "job_lifecycle_requests", &input, &expected).await;
    }

    let replacements = [
        (41, Some(field("id", job)), None, true),
        (42, None, Some(field("offer", claim)), true),
        (
            43,
            Some(field("offer", job)),
            Some(field("id", claim)),
            true,
        ),
        (
            44,
            Some(field("id", foreign)),
            Some(field("offer", foreign)),
            true,
        ),
        (45, None, None, true),
        (46, None, Some(field("offer", job)), false),
        (47, Some(field("id", &job.to_uppercase())), None, true),
        (
            48,
            Some(r#"{"id":null}"#.to_owned()),
            Some(r#"{"offer":null}"#.to_owned()),
            true,
        ),
    ];
    for (n, result, payload, active) in replacements {
        let row_id = id(n);
        let mut fields = vec![
            ("id", row_id.as_str()),
            ("active", if active { "true" } else { "false" }),
        ];
        if let Some(value) = result.as_deref() {
            fields.push(("result", value));
        }
        if let Some(value) = payload.as_deref() {
            fields.push(("payload", value));
        }
        dao_fixture::row(&mut tx, "replacement_requests", &fields).await;
    }
    let ids = [job.to_owned(), claim.to_owned(), job.to_owned()];
    let keys = format!("'{{{job},{claim},{job}}}'::text[]");
    let rule = format!("x.result->>'id'=any({keys}) or x.payload->>'offer'=any({keys})");
    assert_eq!(request::replacements(&ids), rule);
    compare(
        &mut tx,
        "replacement_requests",
        &format!("(({rule}))"),
        &[id(41), id(42)],
    )
    .await;
    let empty = "x.result->>'id'=any('{}'::text[]) or x.payload->>'offer'=any('{}'::text[])";
    assert_eq!(request::replacements(&[]), empty);
    compare(&mut tx, "replacement_requests", empty, &[]).await;
}
