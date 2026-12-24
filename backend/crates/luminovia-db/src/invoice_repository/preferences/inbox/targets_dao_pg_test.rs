use super::targets_dao::removals;
use crate::invoice_repository::dao_fixture;
use crate::invoice_repository::dao_fixture::Kind;
use sqlx::Row;

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn removal_details_preserve_claim_event_pairs() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "notice_removal_details",
        &[
            ("claim_id", Kind::Uuid),
            ("id", Kind::Uuid),
            ("reason", Kind::Text),
            ("appealable", Kind::Boolean),
        ],
    )
    .await;
    let first = "00000000-0000-0000-0000-000000000001";
    let second = "00000000-0000-0000-0000-000000000002";
    let first_event = "00000000-0000-0000-0000-000000000011";
    let second_event = "00000000-0000-0000-0000-000000000012";
    for (claim, event, reason, appealable) in [
        (first, first_event, "first", "true"),
        (second, second_event, "second", "false"),
        (first, second_event, "cross-pair distractor", "false"),
    ] {
        dao_fixture::row(
            &mut tx,
            "notice_removal_details",
            &[
                ("claim_id", claim),
                ("id", event),
                ("reason", reason),
                ("appealable", appealable),
            ],
        )
        .await;
    }
    let mut rows: Vec<(String, String, bool)> = removals(
        &mut tx,
        [
            (first.to_owned(), first_event.to_owned()),
            (second.to_owned(), second_event.to_owned()),
        ],
    )
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.get("claim_id"), r.get("reason"), r.get("appealable")))
    .collect();
    rows.sort();
    assert_eq!(
        rows,
        [
            (first.to_owned(), "first".to_owned(), true),
            (second.to_owned(), "second".to_owned(), false)
        ]
    );
    assert!(removals(&mut tx, []).await.unwrap().is_empty());
}
