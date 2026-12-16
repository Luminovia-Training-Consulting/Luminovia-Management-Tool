use super::{Scope, load};
use crate::invoice_repository::dao_fixture;
use crate::invoice_repository::dao_fixture::Kind;
use sqlx::Row;

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn pending_path_attempt_hides_earlier_released_attempt() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "paths_attempt_history",
        &[
            ("id", Kind::Uuid),
            ("attempt_no", Kind::Integer),
            ("attempt_id", Kind::Uuid),
            ("version", Kind::Integer),
            ("published_version", Kind::Integer),
            ("title", Kind::Text),
            ("scores", Kind::Text),
            ("team_rubric", Kind::Text),
            ("rubric", Kind::Text),
            ("state", Kind::Text),
        ],
    )
    .await;

    dao_fixture::row(
        &mut tx,
        "paths_attempt_history",
        &[
            ("id", "00000000-0000-4000-8000-000000000001"),
            ("published_version", "3"),
            ("attempt_no", "1"),
            ("attempt_id", "00000000-0000-4000-8000-000000000011"),
            ("version", "7"),
            ("title", "Earlier release"),
            ("scores", "{}"),
            ("state", "released"),
        ],
    )
    .await;
    let scope = || Scope::Path(Some("00000000-0000-4000-8000-000000000001"));
    let released = load(&mut tx, scope()).await.unwrap();
    assert_eq!(released.len(), 1);
    assert_eq!(released[0].get::<i32, _>("version"), 7);

    dao_fixture::row(
        &mut tx,
        "paths_attempt_history",
        &[
            ("id", "00000000-0000-4000-8000-000000000001"),
            ("published_version", "3"),
            ("attempt_no", "2"),
            ("attempt_id", "00000000-0000-4000-8000-000000000012"),
            ("title", "Current pending attempt"),
            ("state", "submitted"),
        ],
    )
    .await;

    let rows = load(&mut tx, scope())
        .await
        .expect("DAO query should succeed");
    assert!(rows.is_empty(), "older release leaked past pending attempt");
    let other = "00000000-0000-4000-8000-000000000002";
    dao_fixture::row(
        &mut tx,
        "paths_attempt_history",
        &[
            ("id", other),
            ("attempt_no", "1"),
            ("published_version", "2"),
            ("attempt_id", "00000000-0000-4000-8000-000000000013"),
            ("version", "6"),
            ("state", "released"),
            ("title", "Other"),
        ],
    )
    .await;
    let mixed = load(&mut tx, Scope::Path(None)).await.unwrap();
    assert_eq!(mixed.len(), 1);
    assert_eq!(mixed[0].get::<&str, _>("id"), other);
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn grading_keeps_unreviewed_work() {
    let mut tx = dao_fixture::begin().await;
    assert!(load(&mut tx, Scope::Grade(&[])).await.unwrap().is_empty());
    dao_fixture::table(
        &mut tx,
        "grading_attempt_history",
        &[
            ("id", Kind::Uuid),
            ("attempt_no", Kind::Integer),
            ("attempt_id", Kind::Uuid),
            ("assignment_version", Kind::Integer),
            ("team_rubric", Kind::Json),
            ("rubric", Kind::Json),
            ("version", Kind::Integer),
            ("state", Kind::Text),
            ("scores", Kind::Json),
        ],
    )
    .await;
    let id = "00000000-0000-4000-8000-000000000003";
    dao_fixture::row(
        &mut tx,
        "grading_attempt_history",
        &[
            ("id", id),
            ("attempt_no", "1"),
            ("attempt_id", "00000000-0000-4000-8000-000000000014"),
            ("assignment_version", "1"),
            ("state", "submitted"),
        ],
    )
    .await;
    let rows = load(&mut tx, Scope::Grade(&[id.to_owned()])).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get::<Option<i32>, _>("version"), None);
    assert_eq!(rows[0].get::<&str, _>("state"), "submitted");
}
