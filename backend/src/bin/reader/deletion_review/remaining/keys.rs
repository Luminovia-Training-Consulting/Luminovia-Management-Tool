//! Typed key projections used by deletion preview confirmation.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn row_hash() -> Expr {
    Func::cust("pg_catalog.md5")
        .arg(
            Func::cust("pg_catalog.to_jsonb")
                .arg(Expr::col("x"))
                .cast_as("text"),
        )
        .into()
}

fn actor_gate(filter: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_review_actor"), "a")
            .and_where(filter)
            .take(),
    )
}

fn key_view(
    schema: &'static str,
    table: &'static str,
    fields: &'static [&'static str],
    gate: Expr,
) -> SelectStatement {
    Query::select()
        .columns(fields.iter().map(|field| ("x", *field)))
        .expr_as(row_hash(), "review_hash")
        .from_as((schema, table), "x")
        .and_where(gate)
        .take()
}

pub(super) fn block_label() -> SelectStatement {
    Query::select()
        .expr(Expr::col(("b", "title")).cast_as("text"))
        .from_as(("public", "building_blocks"), "b")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_review_actor"),
            "a",
            Expr::col(("a", "target")).equals(("b", "id")),
        )
        .and_where(Expr::col(("a", "admin")))
        .and_where(Expr::col(("a", "kind")).eq("building_block"))
        .take()
}

pub(super) fn keys() -> Vec<(&'static str, SelectStatement)> {
    let wiki = Expr::col(("a", "admin")).and(Expr::col(("a", "kind")).eq("wiki_page"));
    let forum = Expr::col(("a", "admin"))
        .and(Expr::col(("a", "kind")).is_in(["forum_thread", "forum_post"]));
    let saved = Expr::col(("a", "kind"))
        .eq("saved_job_view")
        .and(Expr::col(("x", "id")).equals(("a", "target")))
        .and(Expr::col(("x", "user_id")).equals(("a", "id")));
    vec![
        (
            "wiki_pages",
            key_view(
                "public",
                "wiki_pages",
                &["id", "current_version", "published_version"],
                actor_gate(wiki.clone()),
            ),
        ),
        (
            "wiki_revisions",
            key_view(
                "public",
                "wiki_revisions",
                &["id", "page_id", "version"],
                actor_gate(wiki),
            ),
        ),
        (
            "forum_threads",
            key_view(
                "public",
                "forum_threads",
                &["id", "accepted_post_id"],
                actor_gate(forum.clone()),
            ),
        ),
        (
            "forum_posts",
            key_view(
                "public",
                "forum_posts",
                &["id", "thread_id"],
                actor_gate(forum.clone()),
            ),
        ),
        (
            "forum_subscriptions",
            key_view(
                "public",
                "forum_subscriptions",
                &["thread_id"],
                actor_gate(forum.clone()),
            ),
        ),
        (
            "forum_reports",
            key_view(
                "public",
                "forum_reports",
                &["id", "post_id"],
                actor_gate(forum.clone()),
            ),
        ),
        (
            "forum_post_revisions",
            key_view(
                "public",
                "forum_post_revisions",
                &["id", "post_id"],
                actor_gate(forum),
            ),
        ),
        (
            "saved_job_views",
            key_view("private", "saved_job_views", &["id"], actor_gate(saved)),
        ),
    ]
}

#[test]
fn deletion_key_views_keep_projection_order_hash_and_actor_gates() {
    use sea_query::PostgresQueryBuilder;
    let label = block_label().to_string(PostgresQueryBuilder);
    assert!(label.contains("building_blocks") && label.contains("building_block"));
    let views = keys();
    assert_eq!(views.len(), 8);
    let expected = [
        (
            "wiki_pages",
            &["id", "current_version", "published_version"][..],
        ),
        ("wiki_revisions", &["id", "page_id", "version"][..]),
        ("forum_threads", &["id", "accepted_post_id"][..]),
        ("forum_posts", &["id", "thread_id"][..]),
        ("forum_subscriptions", &["thread_id"][..]),
        ("forum_reports", &["id", "post_id"][..]),
        ("forum_post_revisions", &["id", "post_id"][..]),
        ("saved_job_views", &["id"][..]),
    ];
    for ((name, query), (expected_name, fields)) in views.iter().zip(expected) {
        assert_eq!(*name, expected_name);
        let sql = query.to_string(PostgresQueryBuilder);
        assert!(sql.contains("review_hash"), "{name}");
        assert!(sql.contains("deletion_review_actor"), "{name}");
        let mut previous = 0;
        for field in fields {
            let index = sql[previous..]
                .find(&format!("\"{field}\""))
                .unwrap_or_else(|| panic!("{name} missing {field}"))
                + previous;
            assert!(index >= previous);
            previous = index + field.len();
        }
    }
}
