//! Class directories and series have different membership and edition rules.
use crate::{
    Projection,
    commands::{Commands, filtered_member, path, scalar_field, uid},
    reader_scope::{grant, operational},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("class_premium", premium()),
    built_view!("class_organisations", organisations()),
    built_view!("class_directory", directory()),
    built_view!("class_entries", entries()),
    built_view!("class_series", series()),
    built_view!("class_contacts", contacts()),
    built_view!("class_defaults", defaults()),
];

fn premium() -> SelectStatement {
    Query::select()
        .columns([
            ("o", "id"),
            ("o", "name"),
            ("p", "enabled"),
            ("p", "version"),
            ("p", "updated_at"),
        ])
        .from_as(("public", "organisations"), "o")
        .join_as(
            LeftJoin,
            ("private", "company_premium_settings"),
            "p",
            Expr::col(("p", "organisation_id")).equals(("o", "id")),
        )
        .and_where(scalar_field("catalogue_actor", "companies"))
        .take()
}
fn membership(condition: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "dashboard_memberships"))
            .and_where(condition)
            .take(),
    )
}
fn organisations() -> SelectStatement {
    let courses = grant("courses.manage");
    let staff = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").is_in(["jobs.manage", "organisations.manage"]))
            .take(),
    );
    let company = Expr::col(("o", "id"));
    let member = membership(Expr::col("organisation_id").eq(company.clone()));
    let single = membership(Expr::col("organisation_id").ne(company)).not();
    Query::select()
        .columns([("o", "id"), ("i", "edition"), ("i", "enabled")])
        .expr_as(courses.clone(), "courses")
        .expr_as(staff.clone(), "staff")
        .expr_as(member.clone(), "member")
        .expr_as(single, "single_company")
        .from_as(("public", "organisations"), "o")
        .from_as(("private", "reader_installation"), "i")
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(operational())
        .and_where(courses.or(staff).or(member))
        .take()
}
fn directory() -> SelectStatement {
    Query::select()
        .columns(["id", "enabled", "staff"])
        .from(("private", "class_organisations"))
        .and_where(Expr::col("edition").eq("internal"))
        .and_where(Expr::col("staff").or(Expr::col("member").and(Expr::col("single_company"))))
        .take()
}
fn listed(schema: &'static str, table: &'static str) -> SelectStatement {
    Query::select()
        .from_as((schema, table), "c")
        .join_as(
            InnerJoin,
            ("private", "class_directory"),
            "d",
            Expr::col(("d", "id")).equals(("c", "organisation_id")),
        )
        .take()
}
fn entries() -> SelectStatement {
    listed("private", "course_classes")
        .columns(["id", "name", "meeting_url", "organisation_id"].map(|k| ("c", k)))
        .and_where(Expr::col(("d", "enabled")))
        .take()
}
fn series() -> SelectStatement {
    let courses = Expr::col(("o", "courses"));
    let dedicated = Expr::col(("o", "member")).and(Expr::col(("o", "single_company")));
    let internal = Expr::col(("o", "edition"))
        .eq("internal")
        .and(Expr::col(("o", "enabled")))
        .and(courses.clone().or(dedicated));
    Query::select()
        .columns(["id", "name", "organisation_id"].map(|k| ("c", k)))
        .from_as(("private", "course_classes"), "c")
        .join_as(
            InnerJoin,
            ("private", "class_organisations"),
            "o",
            Expr::col(("o", "id")).equals(("c", "organisation_id")),
        )
        .and_where(
            Expr::col(("o", "edition"))
                .ne("internal")
                .and(courses)
                .or(internal),
        )
        .take()
}
fn contacts() -> SelectStatement {
    listed("public", "organisation_contacts")
        .columns(["id", "organisation_id", "name", "email", "phone"].map(|k| ("c", k)))
        .and_where(Expr::col(("c", "archived_at")).is_null())
        .take()
}
fn defaults() -> SelectStatement {
    listed("private", "company_dispatch_settings")
        .columns([("c", "organisation_id"), ("c", "contact_id")])
        .take()
}
fn target(key: &'static str) -> Expr {
    Expr::col(key).eq(scalar_field("catalogue_actor", "target"))
}
fn own_company() -> Expr {
    target("organisation_id")
}
fn gate() -> Expr {
    const SETTINGS: &str = "/rpc/save_company_dispatch_settings";
    let allowed = Query::select()
        .expr(1)
        .from(("private", "class_directory"))
        .and_where(target("id"))
        .and_where(Expr::col("enabled").or(path().eq(SETTINGS)))
        .take();
    path()
        .is_in([
            "/rpc/add_company_class_note",
            "/rpc/save_company_dispatch_class",
            SETTINGS,
        ])
        .and(Expr::exists(allowed))
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let active = Expr::col("archived_at").is_null();
    let note = own_company()
        .and(Expr::col("author_id").eq(uid()))
        .and(filtered_member(
            "class_id",
            "class_entries",
            "id",
            own_company(),
        ));
    c.install_built(
        "class_write_",
        gate(),
        &[
            (
                "company",
                "id",
                "public.organisations",
                target("id").and(active.clone()),
                "select,update(id)",
            ),
            (
                "classes",
                "id,organisation_id,name,meeting_url",
                "private.course_classes",
                own_company(),
                "select,insert(organisation_id,name,meeting_url),update(name,meeting_url)",
            ),
            (
                "contacts",
                "id,organisation_id,name,email,phone,archived_at",
                "public.organisation_contacts",
                own_company().and(active),
                "select,insert(organisation_id,name,email,phone),update(id)",
            ),
            (
                "defaults",
                "organisation_id,contact_id",
                "private.company_dispatch_settings",
                own_company(),
                "select,insert,update(contact_id)",
            ),
            (
                "notes",
                "id,class_id,organisation_id,author_id,request_id,comment",
                "private.company_class_notes",
                note,
                "select,insert(class_id,organisation_id,author_id,request_id,comment)",
            ),
        ],
    )
}
