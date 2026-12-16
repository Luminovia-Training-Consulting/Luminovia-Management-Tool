use super::super::key_filter;
use super::{compatibility, predicate};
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
            .from_as(("private", "selector_key_fixture"), "x")
            .and_where(filter)
            .and_where(Expr::col(("x", "active")).eq(true))
            .order_by(("x", "id"), Order::Asc),
    );
    let rows: Vec<(String,)> = sqlx::query_as_with(sql, args).fetch_all(db).await.unwrap();
    rows.into_iter().map(|(id,)| id).collect()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn deletion_key_filters_match_compatibility_and_preserve_scope() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "selector_key_fixture",
        &[
            ("id", Kind::Uuid),
            ("job_id", Kind::Uuid),
            ("claim_id", Kind::Uuid),
            ("active", Kind::Boolean),
        ],
    )
    .await;
    let job = "00000000-0000-4000-8000-000000000010";
    let other_job = "00000000-0000-4000-8000-000000000011";
    let claim = "00000000-0000-4000-8000-000000000020";
    let second_claim = "00000000-0000-4000-8000-000000000021";
    let foreign_claim = "00000000-0000-4000-8000-000000000022";
    let ids = [
        "00000000-0000-4000-8000-000000000001",
        "00000000-0000-4000-8000-000000000002",
        "00000000-0000-4000-8000-000000000003",
        "00000000-0000-4000-8000-000000000004",
        "00000000-0000-4000-8000-000000000005",
        "00000000-0000-4000-8000-000000000006",
    ];
    for (index, row_job, row_claim, active) in [
        (0, job, claim, "true"),
        (1, job, second_claim, "true"),
        (2, other_job, claim, "true"),
        (3, job, claim, "false"),
        (4, job, foreign_claim, "true"),
    ] {
        dao_fixture::row(
            &mut tx,
            "selector_key_fixture",
            &[
                ("id", ids[index]),
                ("job_id", row_job),
                ("claim_id", row_claim),
                ("active", active),
            ],
        )
        .await;
    }
    dao_fixture::row(
        &mut tx,
        "selector_key_fixture",
        &[("id", ids[5]), ("job_id", job), ("active", "true")],
    )
    .await;

    let job_eq = format!("x.job_id='{job}'::uuid");
    let claim_any = format!("x.claim_id=any('{{{claim},{second_claim}}}'::uuid[])");
    let job_rows = [ids[0], ids[1], ids[4], ids[5]];
    let claim_rows = [ids[0], ids[1], ids[2]];
    let scoped_rows = [ids[0], ids[1]];
    let other_job_eq = format!("x.job_id='{other_job}'::uuid");
    let union_rows = [ids[0], ids[1], ids[2], ids[4], ids[5]];
    for (input, expected) in [
        (job_eq.clone(), job_rows.as_slice()),
        (claim_any.clone(), claim_rows.as_slice()),
        ("x.claim_id=any('{}'::uuid[])".to_owned(), &[]),
        (format!("({job_eq}) or ({job_eq})"), job_rows.as_slice()),
        (
            format!("({job_eq}) or ({other_job_eq})"),
            union_rows.as_slice(),
        ),
        (
            format!("(({job_eq} and {claim_any}))"),
            scoped_rows.as_slice(),
        ),
    ] {
        assert!(key_filter::lower(&input).unwrap().is_some(), "{input}");
        let legacy = selected(&mut tx, compatibility(&input).unwrap()).await;
        let typed = selected(&mut tx, predicate(&input).unwrap()).await;
        assert_eq!(typed, legacy, "{input}");
        assert_eq!(typed, expected, "{input}");
    }

    let mixed = format!("({job_eq}) or ({claim_any})");
    assert!(key_filter::lower(&mixed).unwrap().is_none());
    assert_eq!(
        selected(&mut tx, predicate(&mixed).unwrap()).await,
        union_rows
    );
    let combined = format!("(({job_eq} and {claim_any}))");
    let not_covered = predicate(&combined)
        .unwrap()
        .is_not(Expr::Constant(true.into()));
    assert_eq!(
        selected(&mut tx, not_covered).await,
        [ids[2], ids[4], ids[5]]
    );
    let mut scope = super::super::Scope::default();
    let table = "private.selector_key_fixture";
    scope.add(table, combined);
    scope.merge();
    assert_eq!(
        super::super::selection_dao::cleanup_keys(&mut tx, &scope, table, "id")
            .await
            .unwrap(),
        [ids[0], ids[1], ids[3]]
    );
    for (id, missing) in [(ids[0], false), (ids[2], true), (ids[5], true)] {
        assert_eq!(
            super::super::selection_dao::missing(&mut tx, &scope, table, "id", &[id.to_owned()])
                .await
                .unwrap(),
            missing
        );
    }
}
