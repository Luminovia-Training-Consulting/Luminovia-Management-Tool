//! Template choices visible from a wiki page editor or course link.
use crate::commands::distinct;
use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin},
    Query, SelectStatement,
};

fn exists_from(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn wiki_reader_templates() -> SelectStatement {
    let revision_link = Expr::exists(
        exists_from("private", "wiki_revision_course_templates", "x")
            .and_where(Expr::col(("x", "page_id")).equals(("p", "id")))
            .and_where(Expr::col(("x", "revision")).equals(("p", "version")))
            .and_where(Expr::col(("x", "template_id")).equals(("t", "id")))
            .take(),
    );
    let choices = Expr::col(("p", "route"))
        .eq("/rpc/wiki_course_template_choices")
        .and(Expr::col(("p", "editor")))
        .and(Expr::col(("p", "archived")).not())
        .and(distinct(
            Expr::col(("p", "version")),
            Expr::col(("p", "published_version")),
        ))
        .and(Expr::col(("t", "archived_at")).is_null());
    let linked = Expr::col(("p", "route"))
        .eq("/rpc/wiki_course_templates")
        .and(revision_link);
    let route_gate = choices.or(linked);

    let organisation_specific = Expr::col(("p", "org_key"))
        .is_not_null()
        .and(Expr::col(("t", "owner_organisation_id")).equals(("p", "org_key")))
        .and(
            Expr::col(("p", "org_key")).in_subquery(
                Query::select()
                    .column("organisation_id")
                    .from(("private", "dashboard_memberships"))
                    .take(),
            ),
        );

    let client = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("client"))
            .take(),
    );
    let client_public_template = Expr::col(("t", "owner_organisation_id")).is_null().and(
        Expr::col(("t", "building_block_id"))
            .is_not_null()
            .or(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("public", "course_runs"), "r")
                    .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                    .and_where(Expr::col(("r", "organisation_id")).is_not_null())
                    .take(),
            )
            .not()),
    );
    let client_filter = client.not().or(client_public_template);

    let owner_lms = Expr::col(("t", "owner_organisation_id")).in_subquery(
        Query::select()
            .column("organisation_id")
            .from(("private", "reader_lms_clients"))
            .take(),
    );
    let all_runs_lms = Expr::exists(
        exists_from("private", "reader_lms_clients", "m")
            .and_where(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("public", "course_runs"), "r")
                    .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                    .and_where(Expr::col(("r", "organisation_id")).equals(("m", "organisation_id")))
                    .take(),
            ))
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("public", "course_runs"), "r")
                        .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                        .and_where(distinct(
                            Expr::col(("r", "organisation_id")),
                            Expr::col(("m", "organisation_id")),
                        ))
                        .take(),
                )
                .not(),
            )
            .take(),
    );
    let lecturer_run = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
            .and_where(
                Expr::col(("t", "owner_organisation_id"))
                    .is_null()
                    .or(Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id"))),
            )
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("private", "reader_company_blocks"), "b")
                        .and_where(
                            Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                )
                .not(),
            )
            .take(),
    );
    let course_manager = Expr::col(("a", "courses")).or(client_filter.and(
        owner_lms.or(Expr::col(("t", "owner_organisation_id"))
            .is_null()
            .and(all_runs_lms)
            .or(crate::reader_scope::teaching_role().and(lecturer_run))),
    ));
    let scope = organisation_specific.or(Expr::col(("p", "org_key")).is_null().and(course_manager));

    Query::select()
        .columns([("t", "id"), ("t", "title")])
        .expr_as(Expr::col(("t", "archived_at")).is_not_null(), "archived")
        .from_as(("private", "wiki_reader_pages"), "p")
        .join_as(
            CrossJoin,
            ("private", "wiki_reader_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            CrossJoin,
            ("public", "course_templates"),
            "t",
            Expr::val(true),
        )
        .and_where(route_gate)
        .and_where(scope)
        .take()
}

#[test]
fn wiki_template_view_keeps_null_org_routes_and_audience_checks() {
    use sea_query::PostgresQueryBuilder;
    let sql = wiki_reader_templates().to_string(PostgresQueryBuilder);
    for fragment in [
        "/rpc/wiki_course_template_choices",
        "/rpc/wiki_course_templates",
        "published_version",
        "dashboard_memberships",
        "reader_lms_clients",
        "reader_company_blocks",
        "lecturer",
        "building_block_id",
        "IS DISTINCT FROM",
    ] {
        assert!(sql.contains(fragment), "missing {fragment}: {sql}");
    }
    assert!(sql.contains(r#""org_key" IS NULL"#));
    assert!(sql.contains(r#""org_key" IS NOT NULL"#));
}
