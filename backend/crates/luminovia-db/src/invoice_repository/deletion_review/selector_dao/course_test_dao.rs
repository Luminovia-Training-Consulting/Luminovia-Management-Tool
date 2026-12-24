use super::{compatibility, course, predicate};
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
            .order_by(("x", "id"), Order::Asc),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_all(db)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn course_owned_selectors_keep_run_category_and_resource_edges() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "course_resources",
        &[
            ("id", Kind::Uuid),
            ("run_id", Kind::Uuid),
            ("category", Kind::Text),
        ],
    )
    .await;
    for (table, key) in [
        ("course_material_metadata_revisions", "resource_id"),
        ("course_evaluations", "run_id"),
        ("course_evaluation_revisions", "evaluation_id"),
        ("course_sessions", "course_run_id"),
        ("training_session_delivery", "course_session_id"),
    ] {
        dao_fixture::table(&mut tx, table, &[("id", Kind::Uuid), (key, Kind::Uuid)]).await;
    }
    let id = |n: u8| format!("00000000-0000-4000-8000-{n:012}");
    let run = id(1);
    for (n, owner, category) in [
        (11, 1, Some("material")),
        (12, 1, Some("report")),
        (13, 2, Some("material")),
        (14, 1, None),
    ] {
        let resource = id(n);
        let owner = id(owner);
        let mut fields = vec![("id", resource.as_str()), ("run_id", owner.as_str())];
        if let Some(value) = category {
            fields.push(("category", value));
        }
        dao_fixture::row(&mut tx, "course_resources", &fields).await;
        dao_fixture::row(
            &mut tx,
            "course_material_metadata_revisions",
            &[("id", &id(n + 10)), ("resource_id", &resource)],
        )
        .await;
    }
    for (table, key, rows) in [
        (
            "course_evaluations",
            "run_id",
            &[(31, 1), (32, 2), (33, 0)][..],
        ),
        (
            "course_evaluation_revisions",
            "evaluation_id",
            &[(41, 31), (42, 32), (43, 33), (44, 0)][..],
        ),
        ("course_sessions", "course_run_id", &[(61, 1), (62, 2)][..]),
        (
            "training_session_delivery",
            "course_session_id",
            &[(51, 61), (52, 62)][..],
        ),
    ] {
        for &(child, parent) in rows {
            let child = id(child);
            let owner = id(parent);
            let mut fields = vec![("id", child.as_str())];
            if parent != 0 {
                fields.push((key, owner.as_str()));
            }
            dao_fixture::row(&mut tx, table, &fields).await;
        }
    }
    let cases = [
        (
            "training_session_delivery",
            course::Link::Session,
            format!(
                "x.course_session_id in (select id from public.course_sessions where course_run_id='{run}'::uuid)"
            ),
            51,
        ),
        (
            "course_resources",
            course::Link::Material,
            format!("x.run_id='{run}'::uuid and x.category='material'"),
            11,
        ),
        (
            "course_material_metadata_revisions",
            course::Link::Revision,
            format!(
                "x.resource_id in (select id from private.course_resources where run_id='{run}'::uuid and category='material')"
            ),
            21,
        ),
        (
            "course_evaluation_revisions",
            course::Link::Evaluation,
            format!(
                "x.evaluation_id in (select id from private.course_evaluations where run_id='{run}'::uuid)"
            ),
            41,
        ),
    ];
    for (table, link, original, expected) in cases {
        assert_eq!(link.fingerprint(&run), original);
        let input = format!("(({original}))");
        assert!(course::lower(&input).unwrap().is_some(), "{input}");
        let typed = selected(&mut tx, table, predicate(&input).unwrap()).await;
        let old = selected(&mut tx, table, compatibility(&input).unwrap()).await;
        assert_eq!(typed, old, "{input}");
        assert_eq!(typed, [id(expected)], "{input}");
    }
}
