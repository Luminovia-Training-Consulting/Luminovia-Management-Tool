use super::super::{Scope, key_filter::Key};
use super::{compatibility, document, predicate};
use crate::invoice_repository::{
    builder::statement,
    dao_fixture::{self, Kind},
};
use sea_query::{Expr, Order, Query};
use sqlx::PgConnection;

async fn selected(db: &mut PgConnection, filter: Expr) -> Vec<String> {
    let (sql, args) = statement(
        Query::select()
            .column(("x", "id"))
            .from_as(("private", "version_link_fixture"), "x")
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
async fn document_links_resolve_only_owned_versions() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "document_versions",
        &[("id", Kind::Uuid), ("document_id", Kind::Uuid)],
    )
    .await;
    dao_fixture::table(
        &mut tx,
        "version_link_fixture",
        &[
            ("id", Kind::Text),
            ("document_version_id", Kind::Uuid),
            ("submitted_version_id", Kind::Uuid),
            ("file_version_id", Kind::Uuid),
            ("version_id", Kind::Uuid),
        ],
    )
    .await;
    let doc = "00000000-0000-4000-8000-000000000001";
    let other = "00000000-0000-4000-8000-000000000002";
    let first = "00000000-0000-4000-8000-000000000011";
    let second = "00000000-0000-4000-8000-000000000012";
    let foreign = "00000000-0000-4000-8000-000000000013";
    for (version, owner) in [(first, doc), (second, doc), (foreign, other)] {
        dao_fixture::row(
            &mut tx,
            "document_versions",
            &[("id", version), ("document_id", owner)],
        )
        .await;
    }
    for (id, a, b, c) in [
        ("a", first, foreign, foreign),
        ("b", foreign, second, foreign),
        ("c", foreign, foreign, first),
        ("d", second, first, second),
    ] {
        dao_fixture::row(
            &mut tx,
            "version_link_fixture",
            &[
                ("id", id),
                ("document_version_id", a),
                ("submitted_version_id", b),
                ("file_version_id", c),
                ("version_id", a),
            ],
        )
        .await;
    }
    dao_fixture::row(&mut tx, "version_link_fixture", &[("id", "null")]).await;
    let versions = document::submissions(&[first.into(), first.into()]);
    assert_eq!(versions, format!("x.version_id in ('{first}','{first}')"));
    let merged = format!(
        "(({versions}) or ({}))",
        document::submissions(&[second.into()])
    );
    for (input, expected) in [(&versions, &["a"][..]), (&merged, &["a", "d"])] {
        assert!(document::lower(input).unwrap().is_some());
        let typed = selected(&mut tx, predicate(input).unwrap()).await;
        assert_eq!(
            typed,
            selected(&mut tx, compatibility(input).unwrap()).await
        );
        assert_eq!(typed, expected);
    }
    assert!(
        document::lower(&format!("{versions} and x.active"))
            .unwrap()
            .is_none()
    );
    assert!(document::lower("x.version_id in ('invalid')").is_err());
    let mut scope = Scope::default();
    let table = "public.document_versions";
    scope.add(table, Key::Document.one(doc));
    let avatar = format!(
        "x.document_version_id in(select id from public.document_versions where document_id='{doc}'::uuid)"
    );
    assert_eq!(document::avatar(doc), avatar);
    for (rule, expected) in [
        (avatar, ["a", "d"]),
        (
            scope.from(table, "submitted_version_id").unwrap(),
            ["b", "d"],
        ),
        (scope.from(table, "file_version_id").unwrap(), ["c", "d"]),
    ] {
        let input = format!("(({rule}))");
        assert!(document::lower(&input).unwrap().is_some());
        assert!(
            document::lower(&format!("{input} or {input}"))
                .unwrap()
                .is_none()
        );
        let typed = selected(&mut tx, predicate(&input).unwrap()).await;
        assert_eq!(
            typed,
            selected(&mut tx, compatibility(&input).unwrap()).await
        );
        assert_eq!(typed, expected);
    }
}
