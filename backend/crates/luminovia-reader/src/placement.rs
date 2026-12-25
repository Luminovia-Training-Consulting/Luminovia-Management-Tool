//! Class placement is scoped to a single run and its organisation.
//! A teacher may see that a placement exists before the class name is disclosed.
use super::{
    Projection,
    commands::{Commands, filtered_member, path, scalar_field, setting, uid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
};
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("placement_scope", scope()),
    built_view!("placement_current", current()),
    built_view!("placement_classes", classes()),
    built_view!("placement_peers", peers()),
    built_view!("placement_target", target()),
];

fn listed(view: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", view), "v")
            .and_where(Expr::col(("v", "id")).equals(("s", "id")))
            .take(),
    )
}
fn can_place() -> Expr {
    Expr::col(("s", "manager")).or(Expr::col(("s", "client")))
}
fn participant() -> Expr {
    can_place().or(Expr::col(("s", "learner")))
}
fn same_company(left: &'static str, right: &'static str) -> Expr {
    Expr::col((left, "organisation_id")).equals((right, "organisation_id"))
}
fn scope() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "organisation_id"),
            ("s", "manager"),
            ("s", "client"),
            ("s", "learner"),
            ("i", "edition"),
            ("i", "expires_at"),
        ])
        .expr_as(listed("reader_customer_runs"), "disclosed")
        .from_as(("private", "delivery_scope"), "s")
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("s", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(participant().or(Expr::col(("s", "teacher"))))
        .and_where(
            Expr::col(("i", "edition"))
                .ne("internal")
                .or(Expr::col(("i", "enabled"))),
        )
        .and_where(listed("reader_fenced_runs").not())
        .take()
}
fn current() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("a", "version")])
        .expr_as(Expr::col(("c", "id")), "class_id")
        .column(("c", "name"))
        .from_as(("private", "placement_scope"), "s")
        .join_as(
            InnerJoin,
            ("private", "course_class_assignments"),
            "a",
            Expr::col(("a", "course_id"))
                .equals(("s", "id"))
                .and(same_company("a", "s")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_classes"),
            "c",
            Expr::col(("c", "id"))
                .equals(("a", "class_id"))
                .and(same_company("c", "s"))
                .and(participant().or(Expr::col(("s", "disclosed")))),
        )
        .take()
}
fn classes() -> SelectStatement {
    let allowed = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "placement_scope"), "s")
        .and_where(same_company("s", "c"))
        .and_where(can_place())
        .take();
    Query::select()
        .columns([("c", "id"), ("c", "name"), ("c", "organisation_id")])
        .from_as(("private", "course_classes"), "c")
        .and_where(Expr::exists(allowed))
        .take()
}
fn peers() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "class_id"),
            ("a", "organisation_id"),
            ("r", "id"),
            ("t", "title"),
        ])
        .from_as(("private", "course_class_assignments"), "a")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "course_id"))
                .and(same_company("r", "a"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "placement_classes"),
            "c",
            Expr::col(("c", "id"))
                .equals(("a", "class_id"))
                .and(same_company("c", "a")),
        )
        .take()
}
fn target() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "organisation_id")])
        .from_as(("private", "placement_scope"), "s")
        .and_where(can_place())
        .and_where(
            Expr::col(("s", "id"))
                .cast_as("text")
                .eq(setting("luminovia.placement_id")),
        )
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let gate = path().eq("/rpc/set_course_class").and(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "placement_target"))
            .take(),
    ));
    let run = || scalar_field("placement_target", "id");
    let company = || scalar_field("placement_target", "organisation_id");
    let within = || Expr::col("organisation_id").eq(company());
    let own = || Expr::col("user_id").eq(uid());
    let member = own().and(within()).and(Expr::col("removed_at").is_null());
    let class = filtered_member(
        "class_id",
        "placement_classes",
        "id",
        Expr::col("organisation_id").equals(("course_class_assignments", "organisation_id")),
    );
    let assignment = Expr::col("course_id")
        .eq(run())
        .and(within())
        .and(Expr::col("class_id").is_null().or(class));
    let audit = Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("resource_id").eq(run()))
        .and(Expr::col("action").eq("course.class.changed"));
    c.install_built(
        "placement_write_",
        gate,
        &[
            (
                "identity",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton"),
                "select,update(singleton)",
            ),
            (
                "platform",
                "enabled",
                "private.platform_lms_settings",
                Expr::col("enabled"),
                "select,update(enabled)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                Expr::col("id").eq(run()),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("id").eq(company()),
                "select,update(id)",
            ),
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                own(),
                "select,update(role)",
            ),
            (
                "member",
                "organisation_id",
                "public.client_organisation_memberships",
                member,
                "select,update(organisation_id)",
            ),
            (
                "classes",
                "id,organisation_id,name",
                "private.course_classes",
                within(),
                "select,insert(organisation_id,name),update(id)",
            ),
            (
                "assignment",
                "course_id,organisation_id,class_id,version",
                "private.course_class_assignments",
                assignment,
                "select,insert,update(class_id,version)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ],
    )
}

#[test]
fn placement_keeps_disclosure_on_the_optional_class_join() {
    use sea_query::PostgresQueryBuilder;
    let sql = current().to_string(PostgresQueryBuilder);
    assert!(sql.contains("LEFT JOIN"));
    assert!(sql.contains(r#""s"."disclosed""#));
    assert!(!sql.contains(" WHERE "));
    let target = target().to_string(PostgresQueryBuilder);
    assert!(target.contains("luminovia.placement_id"));
    assert!(!target.contains("teacher") && !target.contains("learner"));
}
