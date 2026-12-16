use super::dao;
use crate::invoice_repository::dao_fixture::Kind;
use crate::invoice_repository::{ReadError, dao_fixture};

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn payload_dao_reads_selected_revisions_in_request_order() {
    let mut tx = dao_fixture::begin().await;
    // No relation exists yet, so the empty case must avoid the database.
    assert!(dao::payloads(&mut tx, &[], &[]).await.unwrap().is_empty());
    assert!(matches!(
        dao::payloads(&mut tx, &[], &[7]).await,
        Err(ReadError::Invalid)
    ));
    dao_fixture::table(
        &mut tx,
        "materials_source_payload",
        &[
            ("id", Kind::Uuid),
            ("title", Kind::Text),
            ("version", Kind::Integer),
            ("content", Kind::Json),
        ],
    )
    .await;
    let first = "123e4567-e89b-12d3-a456-426614174000";
    let second = "123e4567-e89b-12d3-a456-426614174001";
    for (id, title, version, content) in [
        (first, "Earlier revision", "6", "[]"),
        (first, "First source", "7", "{}"),
        (second, "Second source", "9", "[]"),
    ] {
        dao_fixture::row(
            &mut tx,
            "materials_source_payload",
            &[
                ("id", id),
                ("title", title),
                ("version", version),
                ("content", content),
            ],
        )
        .await;
    }

    let rows = dao::payloads(&mut tx, &[second, first], &[9, 7])
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (
            rows[0].id.as_str(),
            rows[0].title.as_str(),
            rows[0].version,
            rows[0].body().unwrap()
        ),
        (second, "Second source", 9, "[]")
    );
    assert_eq!(
        (
            rows[1].id.as_str(),
            rows[1].title.as_str(),
            rows[1].version,
            rows[1].body().unwrap()
        ),
        (first, "First source", 7, "{}")
    );
    assert!(matches!(
        dao::payloads(&mut tx, &[first], &[8]).await,
        Err(ReadError::Conflict)
    ));
    let id = first;
    let content = serde_json::Value::String("x".repeat(super::validate::CONTENT_BYTES)).to_string();
    dao_fixture::row(
        &mut tx,
        "materials_source_payload",
        &[
            ("id", id),
            ("title", "Large source"),
            ("version", "1"),
            ("content", &content),
        ],
    )
    .await;
    let rows = dao::payloads(&mut tx, &[id], &[1]).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert!(matches!(rows[0].body(), Err(ReadError::TooLarge)));
}
