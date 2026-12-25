//! Authorisation is applied independently for every resource. In particular,
//! a role granting catalogue access does not imply access to every label.
use super::Projection;
use crate::{
    commands::{path, setting},
    reader_scope::grant,
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin},
    Query, SelectStatement, UnionType,
    extension::postgres::PgBinOper,
};

mod people {
    use crate::reader_scope::lecturer;
    use sea_query::{Expr, ExprTrait, SelectStatement};

    pub(super) fn lecturers() -> SelectStatement {
        let target_admin = Expr::exists(
            sea_query::Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["admin", "management"]))
                .take(),
        );
        super::branch(
            ("public", "profiles"),
            "p",
            Expr::col(("p", "display_name")).cast_as("text"),
            super::nullable_label(),
        )
        .and_where(Expr::col(("a", "kind")).eq("lecturer"))
        .and_where(Expr::col(("a", "users")).and(Expr::col(("a", "roles"))))
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
        .and_where(lecturer(("p", "id")))
        .and_where(
            Expr::col(("a", "admin")).or(Expr::col(("a", "management")).and(target_admin.not())),
        )
        .take()
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("target_catalogue_actor", actor()),
    built_view!("target_course_times", course_times()),
    built_view!("target_catalogue_fields_v3", fields()),
];

fn actor() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "lms"),
            ("a", "jobs"),
            ("a", "companies"),
            ("a", "courses"),
            ("a", "users"),
            ("a", "roles"),
            ("a", "admin"),
            ("a", "management"),
        ])
        .expr_as(setting("luminovia.target_kind"), "kind")
        .expr_as(grant("taxonomy.manage"), "taxonomy")
        .expr_as(grant("announcements.manage"), "announcements")
        .from_as(("private", "catalogue_actor"), "a")
        .and_where(
            Expr::col(("a", "owner"))
                .or(Expr::col(("a", "admin")))
                .or(Expr::col(("a", "management"))),
        )
        .and_where(path().eq("/rpc/platform_json_targets"))
        .take()
}

fn kind(value: &'static str) -> Expr {
    Expr::col(("a", "kind")).eq(value)
}

fn actor_join(query: &mut SelectStatement) -> &mut SelectStatement {
    query.join_as(
        CrossJoin,
        ("private", "target_catalogue_actor"),
        "a",
        Expr::val(true),
    )
}

fn course_times() -> SelectStatement {
    actor_join(
        Query::select()
            .columns([("s", "course_run_id"), ("s", "starts_at")])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            ),
    )
    .and_where(kind("course_run"))
    .and_where(Expr::col(("a", "courses")))
    .take()
}

fn nullable_label() -> Expr {
    Expr::val(Option::<String>::None).cast_as("text")
}

fn label_row(alias: &'static str, label: Expr, secondary: Expr) -> SelectStatement {
    Query::select()
        .column((alias, "id"))
        .expr_as(label, "label")
        .expr_as(secondary, "secondary")
        .take()
}

fn branch(
    table: (&'static str, &'static str),
    alias: &'static str,
    label: Expr,
    secondary: Expr,
) -> SelectStatement {
    actor_join(label_row(alias, label, secondary).from_as(table, alias)).take()
}

fn basic(
    table: (&'static str, &'static str),
    alias: &'static str,
    label: &'static str,
    target: &'static str,
    permission: &'static str,
) -> SelectStatement {
    branch(table, alias, Expr::col((alias, label)), nullable_label())
        .and_where(kind(target))
        .and_where(Expr::col(("a", permission)))
        .take()
}

fn active_org(
    table: (&'static str, &'static str),
    alias: &'static str,
    label: Expr,
    eligibility: Expr,
) -> SelectStatement {
    actor_join(
        label_row(alias, label, nullable_label())
            .from_as(table, alias)
            .join_as(
                InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals((alias, "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            ),
    )
    .and_where(eligibility)
    .take()
}

fn lms_client(alias: &'static str) -> Expr {
    Expr::col((alias, "organisation_id")).in_subquery(
        Query::select()
            .column("organisation_id")
            .from(("private", "reader_lms_clients"))
            .take(),
    )
}

fn companies() -> SelectStatement {
    let member = || {
        Expr::col(("o", "id")).in_subquery(
            Query::select()
                .column("organisation_id")
                .from(("private", "dashboard_memberships"))
                .take(),
        )
    };
    let active = || Expr::col(("o", "archived_at")).is_null();
    let companies = || Expr::col(("a", "companies"));
    let gate = kind("company")
        .and(companies())
        .or(kind("company_lms")
            .and(Expr::col(("a", "lms")))
            .and(active())
            .and(
                companies()
                    .and(Expr::col(("a", "admin")).or(Expr::col(("a", "management"))))
                    .or(member()),
            ))
        .or(kind("company_dispatch_settings")
            .and(active())
            .and(Expr::col(("a", "jobs")).or(companies()).or(member())));
    // Qualify membership on o.id because the actor also exposes id.
    branch(
        ("public", "organisations"),
        "o",
        Expr::col(("o", "name")),
        nullable_label(),
    )
    .and_where(gate)
    .take()
}

fn courses() -> SelectStatement {
    actor_join(
        label_row("r", Expr::col(("t", "title")), nullable_label())
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            ),
    )
    .and_where(kind("course_run"))
    .and_where(Expr::col(("a", "courses")))
    .take()
}

fn announcements() -> SelectStatement {
    actor_join(
        label_row(
            "n",
            Expr::col(("d", "title_de")),
            Expr::col(("d", "title_en")),
        )
        .from_as(("private", "portal_announcements"), "n")
        .join_as(
            InnerJoin,
            ("private", "announcement_revisions"),
            "d",
            Expr::col(("d", "id")).equals(("n", "draft_revision_id")),
        ),
    )
    .and_where(Expr::col(("a", "kind")).is_in(["announcement_draft", "announcement_publication"]))
    .and_where(Expr::col(("a", "announcements")))
    .take()
}

fn fields() -> SelectStatement {
    let topics = branch(
        ("public", "topics"),
        "t",
        Expr::col(("t", "label_de")),
        Expr::col(("t", "label_en")),
    )
    .and_where(kind("taxonomy_topic"))
    .and_where(Expr::col(("a", "taxonomy")))
    .take();
    let classes = active_org(
        ("private", "course_classes"),
        "c",
        Expr::col(("c", "name")),
        kind("company_class").and(Expr::col(("a", "lms"))).and(
            Expr::col(("a", "jobs"))
                .or(Expr::col(("a", "companies")))
                .or(lms_client("c")),
        ),
    );
    let programs = active_org(
        ("private", "learning_programs"),
        "p",
        Expr::col(("p", "title")),
        kind("learning_program")
            .and(Expr::col(("a", "lms")))
            .and(Expr::col(("a", "courses")).or(lms_client("p"))),
    );
    let venues = active_org(
        ("private", "training_venues"),
        "v",
        Expr::col(("v", "details")).binary(PgBinOper::CastJsonField, "name"),
        kind("training_venue").and(Expr::col(("a", "courses"))),
    );
    let work = label_row("t", Expr::col(("t", "title")), nullable_label())
        .from_as(("private", "work_task_templates"), "t")
        .join_as(
            InnerJoin,
            ("private", "target_catalogue_actor"),
            "a",
            Expr::col(("a", "id")).equals(("t", "creator_id")),
        )
        .and_where(kind("work_template"))
        .and_where(
            Expr::col(("t", "shared"))
                .not()
                .or(Expr::col(("a", "jobs"))),
        )
        .take();
    let presets = active_org(
        ("private", "training_operational_presets"),
        "p",
        Expr::col(("p", "name")),
        kind("training_operational_preset").and(Expr::col(("a", "courses"))),
    );
    companies()
        .unions(
            [
                basic(
                    ("public", "course_templates"),
                    "t",
                    "title",
                    "course_template",
                    "courses",
                ),
                courses(),
                basic(("public", "jobs"), "j", "title", "job", "jobs"),
                people::lecturers(),
                topics,
                classes,
                basic(
                    ("public", "organisation_contacts"),
                    "c",
                    "name",
                    "company_contact",
                    "companies",
                ),
                programs,
                venues,
                work,
                presets,
                announcements(),
            ]
            .map(|query| (UnionType::All, query)),
        )
        .take()
}

#[test]
fn target_catalogue_retains_all_branches_and_distinct_scopes() {
    let sql = fields().to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(sql.matches("UNION ALL").count(), 12);
    assert!(sql.contains("dashboard_memberships"));
    assert!(sql.contains("reader_lms_clients"));
    assert!(sql.contains("work_task_templates"));
    assert!(sql.contains("announcement_publication"));
}
