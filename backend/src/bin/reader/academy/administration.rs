use crate::{
    commands::{path, setting, setting_uuid},
    reader_scope::{grant, role, teaching_role},
};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{BinOper, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};

fn now() -> Expr {
    Expr::from(Func::cust("pg_catalog.statement_timestamp"))
}

fn exists(schema: &'static str, table: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from((schema, table))
            .and_where(predicate)
            .take(),
    )
}

fn platform_role(roles: &[&str], permission: &'static str, confirmed: bool) -> Expr {
    let mut query = Query::select();
    query
        .expr(Expr::val(1))
        .from_as(("auth", "users"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "r",
            Expr::col(("r", "user_id")).equals(("u", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "p",
            Expr::col(("p", "role"))
                .equals(("r", "role"))
                .and(Expr::col(("p", "permission")).eq(permission)),
        )
        .and_where(Expr::col(("u", "id")).equals(("a", "id")))
        .and_where(Expr::col(("r", "role")).is_in(roles.iter().copied()));
    if confirmed {
        query.and_where(Expr::col(("u", "email_confirmed_at")).is_not_null());
    }
    Expr::exists(query.take())
}

pub(super) fn academy_actor() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "operational"),
            ("a", "participant"),
            ("i", "expires_at"),
        ])
        .expr_as(setting_uuid("luminovia.academy_course"), "course_id")
        .expr_as(setting_uuid("luminovia.academy_member"), "member_id")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(grant("organisations.manage"), "organisations")
        .expr_as(role("client"), "client")
        .expr_as(teaching_role(), "teacher")
        .expr_as(
            platform_role(&["admin", "management"], "courses.manage", true),
            "administrator",
        )
        .expr_as(platform_role(&["admin"], "courses.manage", true), "admin")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("i", "edition")).ne("internal"))
        .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
        .and_where(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
        .and_where(now().gte(Expr::col(("i", "starts_at"))))
        .and_where(
            now()
                .lt(Expr::col(("i", "expires_at")))
                .or(now().lt(Expr::col(("i", "grace_until")))),
        )
        .take()
}

pub(super) fn academy_organisations() -> SelectStatement {
    let member = exists(
        "public",
        "client_organisation_memberships",
        Expr::col("organisation_id")
            .equals(("o", "id"))
            .and(Expr::col("user_id").equals(("a", "id")))
            .and(Expr::col("removed_at").is_null()),
    );
    Query::select()
        .columns([("o", "id"), ("o", "name"), ("o", "time_zone")])
        .from_as(("public", "organisations"), "o")
        .join_as(
            JoinType::CrossJoin,
            ("private", "academy_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(
            path()
                .eq("/rpc/academy_administration")
                .and(Expr::col(("a", "administrator")))
                .or(path()
                    .eq("/rpc/academy_course_draft_options")
                    .and(Expr::col(("a", "courses")))
                    .and(now().lt(Expr::col(("a", "expires_at")))))
                .or(path()
                    .eq("/rpc/academy_lecturer_block_organisations")
                    .and(Expr::col(("a", "operational")))
                    .and(
                        Expr::col(("a", "organisations"))
                            .or(Expr::col(("a", "client")).and(member)),
                    )),
        )
        .take()
}

fn member_roles() -> Expr {
    let mut roles = Query::select();
    roles
        .column(("ur", "role"))
        .from_as(("public", "user_roles"), "ur")
        .and_where(Expr::col(("ur", "user_id")).equals(("p", "id")));
    roles.order_by_expr(
        Expr::col(("ur", "role")).binary(BinOper::Custom("COLLATE"), Expr::col("C")),
        Order::Asc,
    );
    Func::cust("ARRAY")
        .arg(Expr::SubQuery(None, Box::new(roles.take().into())))
        .into()
}

fn role_overlap(columns: Expr) -> Expr {
    columns.binary(PgBinOper::Overlap, Expr::val("{management,client}"))
}

pub(super) fn academy_members() -> SelectStatement {
    let manager_condition = Expr::col(("a", "administrator"))
        .and(path().eq("/rpc/academy_administration"))
        .and(Expr::col(("a", "admin")).or(Expr::not(role_overlap(Expr::col(("roles", "names"))))));
    let member_role_condition = Expr::col(("a", "admin"))
        .and(Expr::col(("a", "operational")))
        .and(Expr::col(("p", "id")).eq(Expr::col(("a", "member_id"))))
        .and(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
        .and(
            path().eq("/rpc/academy_member_roles").or(path()
                .is_in([
                    "/rpc/academy_set_management",
                    "/rpc/academy_set_member_role",
                ])
                .and(now().lt(Expr::col(("a", "expires_at"))))),
        );
    let member_active_condition = Expr::col(("a", "administrator"))
        .and(Expr::col(("p", "id")).eq(Expr::col(("a", "member_id"))))
        .and(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
        .and(Expr::col(("a", "admin")).or(Expr::not(role_overlap(Expr::col(("roles", "names"))))))
        .and(path().eq("/rpc/academy_set_member_active"))
        .and(now().lt(Expr::col(("a", "expires_at"))));
    Query::select()
        .columns([("p", "id"), ("p", "display_name"), ("p", "active")])
        .expr_as(
            Expr::col(("u", "email_confirmed_at")).is_not_null(),
            "confirmed",
        )
        .expr_as(
            Func::cust("COALESCE")
                .arg(Expr::col(("d", "enabled")))
                .arg(false),
            "delegated",
        )
        .expr_as(Expr::col(("d", "version")).cast_as("integer"), "version")
        .expr_as(Expr::col(("roles", "names")), "roles")
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "academy_actor"),
            "a",
            Expr::val(true),
        )
        .join_lateral(
            JoinType::InnerJoin,
            Query::select().expr_as(member_roles(), "names").take(),
            "roles",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "academy_management_delegations"),
            "d",
            Expr::col(("d", "user_id")).equals(("p", "id")),
        )
        .and_where(
            Func::cust("pg_catalog.cardinality")
                .arg(Expr::col(("roles", "names")))
                .gt(0),
        )
        .and_where(Expr::col(("roles", "names")).binary(
            PgBinOper::Contained,
            Expr::val("{management,client,lecturer,participant}"),
        ))
        .and_where(
            manager_condition
                .or(member_role_condition)
                .or(member_active_condition),
        )
        .take()
}

pub(super) fn academy_member_assignments() -> SelectStatement {
    let mut clients = Query::select()
        .columns([("o", "id"), ("o", "name")])
        .from_as(("public", "client_organisation_memberships"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("m", "organisation_id")),
        )
        .and_where(Expr::col(("r", "role")).eq("client"))
        .and_where(Expr::col(("m", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .take();
    let participants = Query::select()
        .columns([("o", "id"), ("o", "name")])
        .from_as(("private", "company_participant_memberships"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("m", "organisation_id")),
        )
        .and_where(Expr::col(("r", "role")).eq("participant"))
        .and_where(Expr::col(("m", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("m", "status")).eq("active"))
        .take();
    let assignments = clients
        .union(sea_query::UnionType::All, participants)
        .take();
    Query::select()
        .column(("r", "role"))
        .columns([("c", "id"), ("c", "name")])
        .from_as(("private", "academy_members"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "r",
            Expr::col(("r", "user_id")).equals(("p", "id")),
        )
        .join_lateral(JoinType::LeftJoin, assignments, "c", Expr::val(true))
        .and_where(path().is_in(["/rpc/academy_member_roles", "/rpc/academy_set_member_role"]))
        .take()
}

pub(super) fn academy_role_target() -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .column(("p", "roles"))
        .column(("profile", "luminovia_user_id"))
        .expr_as(
            setting_uuid("luminovia.academy_organisation"),
            "organisation_id",
        )
        .expr_as(setting("luminovia.academy_role"), "role")
        .from_as(("private", "academy_members"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "profile",
            Expr::col(("profile", "id")).equals(("p", "id")),
        )
        .and_where(path().eq("/rpc/academy_set_member_role"))
        .and_where(setting("luminovia.academy_role").is_in([
            "management",
            "client",
            "lecturer",
            "participant",
        ]))
        .take()
}

pub(super) fn academy_licence_limits() -> SelectStatement {
    let limit = |name| {
        Func::cust("pg_catalog.jsonb_extract_path_text")
            .arg(Expr::col(("licence", "terms")))
            .arg("limits")
            .arg(name)
            .cast_as("bigint")
    };
    Query::select()
        .columns([
            ("licence", "issued_at"),
            ("licence", "starts_at"),
            ("licence", "expires_at"),
            ("licence", "grace_until"),
        ])
        .expr_as(limit("seat_count"), "seat_limit")
        .expr_as(limit("storage_bytes"), "storage_limit")
        .expr_as(limit("api_requests_per_minute"), "api_requests_per_minute")
        .expr_as(
            Expr::val(Option::<i64>::None).cast_as("bigint"),
            "storage_used",
        )
        .from_as(("private", "installation_identity"), "pin")
        .join_as(
            JoinType::InnerJoin,
            ("private", "installation_verified_licence"),
            "licence",
            Expr::col(("licence", "installation_id")).equals(("pin", "installation_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "academy_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("pin", "singleton")))
        .and_where(Expr::col(("a", "admin")))
        .and_where(path().eq("/rpc/academy_licence_receipt"))
        .take()
}

pub(super) fn academy_archive_courses() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "published"),
            ("r", "archived_at"),
            ("r", "organisation_id"),
            ("r", "time_zone"),
            ("t", "title"),
        ])
        .expr_as(Expr::col(("o", "name")), "organisation_name")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "academy_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "courses")))
        .and_where(path().eq("/rpc/academy_course_archive_runs"))
        .take()
}

pub(super) fn academy_stored_sizes() -> SelectStatement {
    Query::select()
        .expr_as(
            Expr::col(("v", "size_bytes")).cast_as("bigint"),
            "size_bytes",
        )
        .from_as(("public", "document_versions"), "v")
        .and_where(exists("private", "academy_licence_limits", Expr::val(true)))
        .take()
}

pub(super) fn academy_archive_sessions() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("s", "course_run_id")), "id")
        .column(("s", "starts_at"))
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_archive_courses"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}

pub(super) fn academy_draft_templates() -> SelectStatement {
    Query::select()
        .columns([("t", "id"), ("t", "title"), ("t", "owner_organisation_id")])
        .from_as(("public", "course_templates"), "t")
        .join_as(
            JoinType::CrossJoin,
            ("private", "academy_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("t", "archived_at")).is_null())
        .and_where(Expr::col(("a", "courses")))
        .and_where(now().lt(Expr::col(("a", "expires_at"))))
        .and_where(path().eq("/rpc/academy_course_draft_options"))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn academy_administration_views_keep_subscription_and_actor_gates() {
        let actor = academy_actor().to_string(PostgresQueryBuilder);
        assert!(actor.contains("licensed_release"));
        assert!(actor.contains("academy_course"));

        let organisations = academy_organisations().to_string(PostgresQueryBuilder);
        assert!(organisations.contains("academy_lecturer_block_organisations"));
        assert!(organisations.contains("client_organisation_memberships"));

        let members = academy_members().to_string(PostgresQueryBuilder);
        assert!(members.contains("academy_management_delegations"));
        assert!(members.contains("academy_set_member_active"));

        let licence = academy_licence_limits().to_string(PostgresQueryBuilder);
        assert!(licence.contains("storage_bytes"));
        assert!(licence.contains("academy_licence_receipt"));
    }
}
