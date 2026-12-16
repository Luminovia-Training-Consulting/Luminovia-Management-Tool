use super::dao::{self, Selection};
use crate::invoice_repository::dao_fixture;
use crate::invoice_repository::dao_fixture::Kind;
use sqlx::Row;

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn selected_financial_and_terms_are_joined_to_their_own_claims() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "reconcile_base",
        &[
            ("id", Kind::Uuid),
            ("currency", Kind::Text),
            ("status", Kind::Text),
            ("total_amount", Kind::MoneyAmount),
            ("gross_total_amount", Kind::MoneyAmount),
            ("compensation", Kind::MoneyAmount),
            ("gross", Kind::Boolean),
            ("job_id", Kind::Uuid),
            ("title", Kind::Text),
            ("customer_name", Kind::Text),
            ("display_name", Kind::Text),
        ],
    )
    .await;
    dao_fixture::table(
        &mut tx,
        "reconcile_terms",
        &[
            ("id", Kind::Uuid),
            ("version", Kind::Integer),
            ("revised", Kind::Text),
        ],
    )
    .await;
    dao_fixture::table(
        &mut tx,
        "reconcile_gross",
        &[
            ("id", Kind::Uuid),
            ("amendment_id", Kind::Uuid),
            ("gross_total_amount", Kind::MoneyAmount),
        ],
    )
    .await;

    let first = "d766c460-21b8-4fb9-805e-74603ea897ad";
    let second = "a33fc7ef-77a3-4f96-8e17-edf42132aebb";
    let amendment = "123e4567-e89b-12d3-a456-426614174000";
    for (id, title) in [(first, "first"), (second, "second")] {
        dao_fixture::row(
            &mut tx,
            "reconcile_base",
            &[
                ("id", id),
                ("currency", "USD"),
                ("status", "accepted"),
                ("total_amount", "10.00"),
                ("gross_total_amount", "12.00"),
                ("compensation", "10.00"),
                ("gross", "false"),
                ("job_id", "223e4567-e89b-12d3-a456-426614174000"),
                ("title", title),
                ("customer_name", "customer"),
                ("display_name", "worker"),
            ],
        )
        .await;
    }
    dao_fixture::row(
        &mut tx,
        "reconcile_terms",
        &[("id", first), ("version", "17"), ("revised", "term-one")],
    )
    .await;
    dao_fixture::row(
        &mut tx,
        "reconcile_gross",
        &[
            ("id", second),
            ("amendment_id", amendment),
            ("gross_total_amount", "22.00"),
        ],
    )
    .await;

    let mut selected = Selection::with_capacity(2);
    selected.push(first.to_owned(), Some(17), None);
    selected.push(second.to_owned(), None, Some(amendment.to_owned()));
    let rows = dao::claims(&mut tx, selected).await.unwrap();
    assert_eq!(rows.len(), 2);
    let first_row = rows
        .iter()
        .find(|row| row.try_get::<&str, _>("id").unwrap() == first)
        .unwrap();
    let second_row = rows
        .iter()
        .find(|row| row.try_get::<&str, _>("id").unwrap() == second)
        .unwrap();
    assert_eq!(
        first_row.try_get::<Option<&str>, _>("revised").unwrap(),
        Some("term-one")
    );
    assert_eq!(
        first_row
            .try_get::<Option<String>, _>("revised_gross")
            .unwrap(),
        None
    );
    assert_eq!(
        second_row.try_get::<Option<&str>, _>("revised").unwrap(),
        None
    );
    assert_eq!(
        second_row
            .try_get::<Option<String>, _>("revised_gross")
            .unwrap()
            .as_deref(),
        Some("22.00")
    );
}
