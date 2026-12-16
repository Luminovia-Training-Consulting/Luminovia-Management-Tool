use super::super::{Scope, key_filter::Key};
use super::{academic, compatibility, predicate};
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
            .order_by(("x", "id"), Order::Asc),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_all(db)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn academic_scope_preserves_independent_course_and_file_ownership() {
    let mut tx = dao_fixture::begin().await;
    for (table, columns) in [
        ("course_runs", &[("id", Kind::Uuid)][..]),
        (
            "document_versions",
            &[("id", Kind::Uuid), ("document_id", Kind::Uuid)],
        ),
        (
            "course_assignments",
            &[("id", Kind::Uuid), ("run_id", Kind::Uuid)],
        ),
        (
            "course_assignment_attempts",
            &[
                ("id", Kind::Uuid),
                ("assignment_id", Kind::Uuid),
                ("file_version_id", Kind::Uuid),
            ],
        ),
        (
            "course_assignment_reviews",
            &[("id", Kind::Uuid), ("attempt_id", Kind::Uuid)],
        ),
        (
            "notifications",
            &[
                ("id", Kind::Uuid),
                ("kind", Kind::Text),
                ("resource_id", Kind::Uuid),
            ],
        ),
    ] {
        dao_fixture::table(&mut tx, table, columns).await;
    }
    let id = |n: u8| format!("00000000-0000-4000-8000-{n:012}");
    let target_course = id(1);
    let target_doc = id(3);
    for course in [1, 2] {
        dao_fixture::row(&mut tx, "course_runs", &[("id", &id(course))]).await;
    }
    for (table, relation, records) in [
        ("document_versions", "document_id", &[(5, 3), (6, 4)][..]),
        ("course_assignments", "run_id", &[(11, 1), (12, 2)]),
        (
            "course_assignment_reviews",
            "attempt_id",
            &[(31, 21), (32, 22), (33, 23), (34, 24), (35, 25)],
        ),
    ] {
        for &(key, parent) in records {
            dao_fixture::row(&mut tx, table, &[("id", &id(key)), (relation, &id(parent))]).await;
        }
    }
    dao_fixture::row(&mut tx, "course_assignment_reviews", &[("id", &id(36))]).await;
    for (key, assignment, file) in [
        (21, Some(11), Some(6)),
        (22, Some(12), Some(5)),
        (23, Some(11), Some(5)),
        (24, Some(12), Some(6)),
        (25, None, None),
        (26, None, Some(5)),
    ] {
        let row_id = id(key);
        let assignment = assignment.map(id);
        let file = file.map(id);
        let mut fields = vec![("id", row_id.as_str())];
        if let Some(value) = assignment.as_deref() {
            fields.push(("assignment_id", value));
        }
        if let Some(value) = file.as_deref() {
            fields.push(("file_version_id", value));
        }
        dao_fixture::row(&mut tx, "course_assignment_attempts", &fields).await;
    }
    for (key, attempt, kind) in [
        (41, 21, "course_assignment_feedback"),
        (42, 22, "course_assignment_feedback"),
        (43, 23, "course_assignment_feedback"),
        (44, 24, "course_assignment_feedback"),
        (45, 25, "course_assignment_feedback"),
        (46, 23, "wrong_kind"),
    ] {
        dao_fixture::row(
            &mut tx,
            "notifications",
            &[
                ("id", &id(key)),
                ("kind", kind),
                ("resource_id", &id(attempt)),
            ],
        )
        .await;
    }
    dao_fixture::row(
        &mut tx,
        "notifications",
        &[("id", &id(47)), ("kind", "course_assignment_feedback")],
    )
    .await;

    for (course, file, attempts, reviews, notices) in [
        (true, false, &[21, 23][..], &[31, 33][..], &[41, 43][..]),
        (false, true, &[22, 23, 26], &[32, 33], &[42, 43]),
        (true, true, &[21, 22, 23, 26], &[31, 32, 33], &[41, 42, 43]),
    ] {
        let mut scope = Scope::default();
        if course {
            scope.add("public.course_runs", Key::Id.one(&target_course));
        }
        if file {
            scope.add("public.document_versions", Key::Document.one(&target_doc));
        }
        scope.academic();
        let assignment = scope.selector("private.course_assignments");
        assert_eq!(assignment.is_some(), course);
        for (relation, table, filter, expected) in [
            ("private", "course_assignments", assignment, &[11][..]),
            (
                "private",
                "course_assignment_attempts",
                Some(
                    scope
                        .selector("private.course_assignment_attempts")
                        .unwrap(),
                ),
                attempts,
            ),
            (
                "private",
                "course_assignment_reviews",
                Some(scope.selector("private.course_assignment_reviews").unwrap()),
                reviews,
            ),
            (
                "public",
                "notifications",
                Some(scope.selector("public.notifications").unwrap()),
                notices,
            ),
        ] {
            let Some(input) = filter else { continue };
            assert!(academic::lower(&input).unwrap().is_some(), "{input}");
            let typed = selected(&mut tx, (relation, table), predicate(&input).unwrap()).await;
            let old = selected(&mut tx, (relation, table), compatibility(&input).unwrap()).await;
            assert_eq!(typed, old, "{input}");
            assert_eq!(
                typed,
                expected.iter().copied().map(id).collect::<Vec<_>>(),
                "{input}"
            );
        }
    }
}
