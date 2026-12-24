use super::{Target, dao};
use crate::invoice_repository::dao_fixture::Kind;
use crate::invoice_repository::{
    builder::{statement, text},
    dao_fixture,
};
use sea_query::{Order, Query};

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn slot_dao_locks_filters_busy_and_inserts_each_target() {
    let claim = "123e4567-e89b-12d3-a456-426614174000";
    let teacher = "123e4567-e89b-12d3-a456-426614174001";
    let first = "2026-03-03 10:00:00+00";
    let second = "2026-03-03 12:00:00+00";
    let first_end = "2026-03-03 11:00:00+00";
    let second_end = "2026-03-03 13:00:00+00";
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(&mut tx, "slot_writer_profile", &[("id", Kind::Uuid)]).await;
    assert!(!dao::lock(&mut tx).await.unwrap());
    dao_fixture::row(&mut tx, "slot_writer_profile", &[("id", teacher)]).await;
    assert!(dao::lock(&mut tx).await.unwrap());

    let time_columns = [("starts_at", Kind::Instant), ("ends_at", Kind::Instant)];
    dao_fixture::table(&mut tx, "slot_writer_busy", &time_columns).await;
    for (start, end) in [(first, first_end), (second, second_end)] {
        dao_fixture::row(
            &mut tx,
            "slot_writer_busy",
            &[("starts_at", start), ("ends_at", end)],
        )
        .await;
    }
    let busy = dao::windows(&mut tx, first_end.into(), second_end.into())
        .await
        .unwrap();
    assert_eq!(busy, [(second.to_owned(), second_end.to_owned())]);

    for target in Target::ALL {
        let (_, table) = target.views();
        dao_fixture::table(
            &mut tx,
            table,
            &[
                ("claim_id", Kind::Uuid),
                ("lecturer_id", Kind::Uuid),
                time_columns[0],
                time_columns[1],
            ],
        )
        .await;
        let inserted = dao::reserve(
            &mut tx,
            target,
            claim,
            teacher,
            vec![first.into(), second.into()],
            vec![first_end.into(), second_end.into()],
        )
        .await
        .unwrap();
        assert_eq!(inserted.rows_affected(), 2);

        let (sql, args) = statement(
            Query::select()
                .exprs(["claim_id", "lecturer_id", "starts_at", "ends_at"].map(text))
                .from(("private", table))
                .order_by("starts_at", Order::Asc),
        );
        let rows: Vec<(String, String, String, String)> = sqlx::query_as_with(sql, args)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        assert_eq!(
            rows,
            [
                (
                    claim.to_owned(),
                    teacher.to_owned(),
                    first.to_owned(),
                    first_end.to_owned()
                ),
                (
                    claim.into(),
                    teacher.into(),
                    second.into(),
                    second_end.into()
                ),
            ],
            "{table}"
        );
    }
}
