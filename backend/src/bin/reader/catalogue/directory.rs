//! Catalogue actor capabilities and account/company directory facts.
use crate::commands::setting_uuid;
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

fn role(role_name: &'static str) -> Expr {
    exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq(role_name))
            .take(),
    )
}

pub(super) fn catalogue_actor() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("a", "id")), "id")
        .expr_as(Expr::col(("a", "manager")), "jobs")
        .expr_as(Expr::col(("i", "enabled")), "lms")
        .expr_as(grant("users.manage"), "users")
        .expr_as(grant("users.roles.manage"), "roles")
        .expr_as(grant("qualifications.verify"), "verify")
        .expr_as(grant("organisations.manage"), "companies")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(role("admin"), "admin")
        .expr_as(role("management"), "management")
        .expr_as(role("owner"), "owner")
        .expr_as(setting_uuid("luminovia.catalogue_id"), "target")
        .from_as(("private", "market_actor"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .take()
}

pub(super) fn company_directory() -> SelectStatement {
    let delivery = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "delivery_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_customer_runs"),
                "r",
                Expr::col(("r", "id")).equals(("s", "id")),
            )
            .and_where(Expr::col(("s", "organisation_id")).equals(("o", "id")))
            .and_where(
                Expr::col(("s", "manager"))
                    .or(Expr::col(("s", "client")))
                    .or(Expr::col(("s", "teacher")))
                    .or(Expr::col(("s", "learner"))),
            )
            .take(),
    );
    let released_course = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_customer_runs"),
                "released",
                Expr::col(("released", "id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "organisation_id")).equals(("o", "id")))
            .and_where(
                grant("courses.manage").or(exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_lms_clients"), "x")
                        .and_where(Expr::col(("x", "organisation_id")).equals(("o", "id")))
                        .take(),
                )),
            )
            .take(),
    );
    Query::select()
        .columns([
            ("o", "id"),
            ("o", "name"),
            ("o", "country"),
            ("o", "time_zone"),
            ("o", "industry"),
            ("o", "city"),
            ("o", "tags"),
            ("o", "archived_at"),
        ])
        .from_as(("public", "organisations"), "o")
        .and_where(crate::commands::path().eq("/rpc/organisation_directory"))
        .and_where(exists(
            Query::select()
                .column("operational")
                .from(("private", "reader_identity"))
                .and_where(Expr::col("operational"))
                .take(),
        ))
        .and_where(
            grant("organisations.manage")
                .or(delivery)
                .or(released_course),
        )
        .take()
}

pub(super) fn company_directory_memberships() -> SelectStatement {
    Query::select()
        .columns([("m", "user_id"), ("m", "organisation_id")])
        .from_as(("public", "client_organisation_memberships"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_identity"),
            "a",
            Expr::col(("a", "operational")),
        )
        .and_where(crate::commands::path().eq("/rpc/organisation_directory"))
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .and_where(
            Expr::col(("a", "id"))
                .equals(("m", "user_id"))
                .or(grant("users.roles.manage")),
        )
        .take()
}

pub(super) fn company_directory_contacts() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("c", "name"),
            ("c", "position"),
            ("c", "email"),
            ("c", "phone"),
            ("c", "notes"),
            ("c", "archived_at"),
        ])
        .from_as(("public", "organisation_contacts"), "c")
        .and_where(crate::commands::path().eq("/rpc/organisation_directory"))
        .and_where(grant("organisations.manage"))
        .take()
}

pub(super) fn company_directory_notes() -> SelectStatement {
    Query::select()
        .columns(["organisation_id", "private_notes"])
        .from(("public", "organisation_private_details"))
        .and_where(crate::commands::path().eq("/rpc/organisation_directory"))
        .and_where(grant("organisations.manage"))
        .take()
}

pub(super) fn catalogue_people() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "display_name"),
            ("p", "locale"),
            ("p", "time_zone"),
            ("p", "active"),
        ])
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "catalogue_actor"),
            "a",
            Expr::col(("a", "target"))
                .equals(("p", "id"))
                .and(Expr::col(("p", "id")).ne(Expr::col(("a", "id")))),
        )
        .and_where(Expr::col(("a", "roles")))
        .and_where(Expr::col(("a", "users")).or(Expr::col(("a", "verify"))))
        .take()
}

pub(super) fn catalogue_roles() -> SelectStatement {
    Query::select()
        .column(("r", "role"))
        .from_as(("public", "user_roles"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "catalogue_people"),
            "p",
            Expr::col(("p", "id")).equals(("r", "user_id")),
        )
        .take()
}
