//! Search only fields visible to the caller. Apply customer disclosure
//! before matching so a hidden name cannot influence search results.
use super::{
    Projection,
    commands::{path, scalar_field},
    reader_scope::grant,
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
#[path = "search/courses.rs"]
mod courses;
const STAFF: [&str; 5] = [
    "lecturer",
    "senior_lecturer",
    "admin",
    "owner",
    "management",
];
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("search_actor", actor()),
    built_view!("search_jobs", jobs()),
    built_view!("search_wiki", wiki()),
    built_view!("search_threads", threads()),
    built_view!("search_posts", posts()),
    built_view!("search_people", people()),
    built_view!("search_runs", courses::runs()),
    built_view!("search_courses", courses::courses()),
    built_view!("search_clients", courses::clients()),
    built_view!(
        "search_contracts",
        personal(
            "contracts",
            ["id", "title"],
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", "reader_grants"))
                    .and_where(
                        Expr::col("permission").is_in(["contracts.read", "contracts.manage"])
                    )
                    .take()
            )
        )
    ),
    built_view!(
        "search_finance",
        personal(
            "invoices",
            ["id", "number", "currency"],
            grant("finance.manage")
        )
    ),
];

fn col(alias: &'static str, k: &'static str) -> Expr {
    Expr::col((alias, k))
}
fn actor() -> SelectStatement {
    let staff = Query::select()
        .expr(1)
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in(STAFF))
        .take();
    Query::select()
        .columns(["id", "operational", "participant"])
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("organisations.manage"), "companies")
        .expr_as(grant("wiki.manage"), "wiki")
        .expr_as(Expr::exists(staff), "staff")
        .from(("private", "reader_identity"))
        .and_where(Expr::col("operational").or(Expr::col("participant")))
        .and_where(scalar_field("reader_installation", "edition").eq("internal"))
        .and_where(path().eq("/rpc/unified_search"))
        .take()
}

fn jobs() -> SelectStatement {
    let visible = Query::select()
        .expr(1)
        .from(("private", "reader_customer_jobs"))
        .and_where(Expr::col("id").equals(("j", "id")))
        .take();
    Query::select()
        .columns([("j", "id"), ("j", "title"), ("j", "description")])
        .expr_as(
            Expr::case(Expr::exists(visible), col("j", "customer_name")).finally(""),
            "customer",
        )
        .from_as(("private", "reader_visible_jobs"), "v")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            col("j", "id").equals(("v", "id")),
        )
        .and_where(scalar_field("search_actor", "operational"))
        .take()
}

fn wiki() -> SelectStatement {
    let editor = col("p", "owner_id")
        .equals(("a", "id"))
        .or(col("a", "wiki"));
    let version =
        Expr::case(editor, col("p", "current_version")).finally(col("p", "published_version"));
    Query::select()
        .columns([
            ("p", "id"),
            ("v", "title"),
            ("v", "locale"),
            ("v", "content_text"),
        ])
        .from_as(("private", "search_actor"), "a")
        .join_as(
            InnerJoin,
            ("public", "wiki_pages"),
            "p",
            col("a", "staff")
                .and(col("a", "operational"))
                .and(col("p", "archived").not()),
        )
        .join_as(
            InnerJoin,
            ("public", "wiki_revisions"),
            "v",
            col("v", "page_id")
                .equals(("p", "id"))
                .and(col("v", "version").eq(version)),
        )
        .take()
}
fn threads() -> SelectStatement {
    let staff = Query::select()
        .expr(Expr::col("operational").and(Expr::col("staff")))
        .from(("private", "search_actor"))
        .take();
    Query::select()
        .columns(["id", "title"])
        .from(("public", "forum_threads"))
        .and_where(Expr::col("archived").not())
        .and_where(Expr::from(staff))
        .take()
}
fn posts() -> SelectStatement {
    Query::select()
        .columns([("p", "thread_id"), ("p", "content_text")])
        .from_as(("public", "forum_posts"), "p")
        .join_as(
            InnerJoin,
            ("private", "search_threads"),
            "t",
            col("t", "id").equals(("p", "thread_id")),
        )
        .and_where(col("p", "deleted_at").is_null())
        .take()
}
fn people() -> SelectStatement {
    let staff = Query::select()
        .expr(1)
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").equals(("p", "id")))
        .and_where(Expr::col("role").is_in(STAFF))
        .take();
    Query::select()
        .columns(["id", "display_name", "bio_de", "bio_en"].map(|k| ("p", k)))
        .from_as(("private", "profile_people"), "a")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id").equals(("a", "id")).and(col("p", "active")),
        )
        .and_where(scalar_field("search_actor", "operational"))
        .and_where(Expr::exists(staff))
        .take()
}
fn personal<const N: usize>(
    table: &'static str,
    fields: [&'static str; N],
    access: Expr,
) -> SelectStatement {
    Query::select()
        .columns(fields.map(|k| ("item", k)))
        .from_as(("private", "search_actor"), "a")
        .from_as(("public", table), "item")
        .and_where(col("a", "operational"))
        .and_where(col("item", "user_id").equals(("a", "id")).or(access))
        .take()
}

#[test]
fn search_masks_customers_and_scopes_the_latest_wiki_revision() {
    use sea_query::PostgresQueryBuilder;
    let listing = jobs().to_string(PostgresQueryBuilder);
    assert!(listing.contains("reader_customer_jobs") && listing.contains("ELSE ''"));
    let page = wiki().to_string(PostgresQueryBuilder);
    for term in [
        "owner_id",
        "current_version",
        "published_version",
        "archived",
    ] {
        assert!(page.contains(term), "{page}");
    }
}
