use super::super::{Scope, key_filter::Key, selection_dao::Review};
use super::{Catalog, Foreign};
use crate::invoice_repository::dao_fixture::{self, Kind};

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn reference_checks_preserve_quoted_keys_and_both_join_columns() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "ref_parent",
        &[("code", Kind::Text), ("revision", Kind::Integer)],
    )
    .await;
    dao_fixture::table(
        &mut tx,
        "ref_child",
        &[
            ("id", Kind::Uuid),
            ("parent_code", Kind::Text),
            ("parent_revision", Kind::Integer),
        ],
    )
    .await;
    for code in ["x.notes", "y.notes"] {
        dao_fixture::row(&mut tx, "ref_parent", &[("code", code), ("revision", "1")]).await;
    }
    let id = "00000000-0000-4000-8000-000000000033";
    dao_fixture::row(
        &mut tx,
        "ref_child",
        &[
            ("id", id),
            ("parent_code", "x.notes"),
            ("parent_revision", "1"),
        ],
    )
    .await;
    let parent = "private.ref_parent";
    let fk = Foreign {
        child: "private.ref_child".into(),
        name: "parent_fk".into(),
        cascade: false,
        columns: vec![
            ("parent_code".into(), "code".into()),
            ("parent_revision".into(), "revision".into()),
        ],
    };
    let mut catalog = Catalog::default();
    catalog.keys.insert(
        parent.into(),
        vec![("code".into(), false), ("revision".into(), false)],
    );
    let mut scope = Scope::default();
    scope.add(parent, "x.revision=1");
    catalog.freeze(&mut tx, &mut scope).await.unwrap();
    let both = scope.selector(parent).unwrap();
    assert!(both.contains("(x.notes,1)") && both.contains("(y.notes,1)"));
    let first = "row(x.code,x.revision)::text in ('(x.notes,1)')";
    let second = "row(x.code,x.revision)::text in ('(y.notes,1)')";
    for mode in [Review::Direct, Review::Other, Review::Restricted] {
        for (rule, covered, expected) in [
            (first, None, true),
            (second, None, false),
            (&both, None, true),
            (first, Some(Key::Id.one(id)), false),
        ] {
            let check = mode.reference(parent, rule, &fk, covered).unwrap();
            assert_eq!(check.exists(&mut tx).await.unwrap(), expected, "{rule}");
        }
    }
    dao_fixture::row(
        &mut tx,
        "ref_parent",
        &[("code", "x.notes"), ("revision", "2")],
    )
    .await;
    let check = Review::Direct
        .reference(parent, "x.revision=2", &fk, None)
        .unwrap();
    assert!(!check.exists(&mut tx).await.unwrap());
}
