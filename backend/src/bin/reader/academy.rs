//! Paid Academy facts, with account, licence and target scoping at the reader boundary.
use super::Projection;

pub(super) mod seats {
    use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, Func, Query, SelectStatement, UnionType, WithClause,
    };

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn seat_limit() -> Expr {
        c("l", "terms")
            .binary(PgBinOper::GetJsonField, "limits")
            .binary(PgBinOper::CastJsonField, "seat_count")
            .cast_as("bigint")
    }

    pub(super) fn reader() -> SelectStatement {
        let path = crate::commands::path();
        let live =
            c("a", "administrator").and(c("a", "expires_at").gt(Func::cust("statement_timestamp")));
        let member = Query::select()
            .expr(1)
            .from(("private", "academy_members"))
            .take();
        let scope = Query::select()
            .columns([("pin", "installation_id"), ("a", "member_id")])
            .expr_as(seat_limit(), "seat_limit")
            .from_as(("private", "installation_identity"), "pin")
            .join_as(
                InnerJoin,
                ("private", "installation_verified_licence"),
                "l",
                c("l", "installation_id").equals(("pin", "installation_id")),
            )
            .join_as(
                CrossJoin,
                ("private", "academy_actor"),
                "a",
                sea_query::Condition::all(),
            )
            .and_where(c("pin", "singleton"))
            .and_where(
                live.clone()
                    .and(path.clone().is_in([
                        "/rpc/reserve_academy_account",
                        "/rpc/academy_reserve_invitation_delivery_retry",
                    ]))
                    .or(c("a", "admin").and(path.clone().eq("/rpc/academy_licence_receipt")))
                    .or(live
                        .and(path.eq("/rpc/academy_set_member_active"))
                        .and(Expr::exists(member))),
            )
            .take();
        statement(scope)
    }

    pub(crate) fn identity() -> SelectStatement {
        let now = || Func::cust("statement_timestamp");
        let terms = c("l", "terms");
        let scope = Query::select()
            .column(("s", "installation_id"))
            .expr_as(
                Expr::val(Option::<String>::None).cast_as("uuid"),
                "member_id",
            )
            .expr_as(seat_limit(), "seat_limit")
            .from_as(("private", "identity_scope"), "s")
            .join_as(
                InnerJoin,
                ("private", "installation_verified_licence"),
                "l",
                c("l", "installation_id").equals(("s", "installation_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "academy_course_access"),
                "a",
                c("a", "installation_id").equals(("s", "installation_id")),
            )
            .and_where(c("s", "op").eq("reserve"))
            .and_where(
                terms
                    .binary(PgBinOper::CastJsonField, "release_commit")
                    .eq(c("a", "release_commit")),
            )
            .and_where(c("l", "starts_at").lte(now()))
            .and_where(c("l", "expires_at").gt(now()))
            .take();
        statement(scope)
    }

    // Return one licence row even on empty installations. Each reservation
    // receives a statement-local token to group alternative email matches.
    fn statement(scope: SelectStatement) -> SelectStatement {
        let scope_exists = Query::select().expr(1).from("scope").take();
        let role = Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "r")
            .and_where(c("r", "user_id").equals(("u", "id")))
            .take();
        let holders = Query::select()
            .column(("u", "id"))
            .expr_as(Func::lower(c("u", "email")), "email")
            .column(("u", "created_at"))
            .from_as(("auth", "users"), "u")
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                c("p", "id").equals(("u", "id")).and(c("p", "active")),
            )
            .and_where(Expr::exists(scope_exists))
            .and_where(Expr::exists(role))
            .take();
        let requests = Query::select()
            .expr_as(Func::cust("gen_random_uuid"), "token")
            .columns([("q", "user_id"), ("q", "email"), ("q", "created_at")])
            .from_as(("private", "academy_account_requests"), "q")
            .join_as(
                InnerJoin,
                "scope",
                "s",
                c("s", "installation_id").equals(("q", "installation_id")),
            )
            .and_where(c("q", "status").is_in(["reserved", "cleanup"]))
            .take();
        let null = || Expr::val(Option::<String>::None);
        let mut licence = Query::select();
        licence
            .expr_as(Expr::val("licence").cast_as("text"), "kind")
            .column("seat_limit")
            .expr_as(null().cast_as("uuid"), "token")
            .from("scope");
        for name in [
            "bound",
            "holder_id",
            "holder_email",
            "holder_new",
            "member_id",
            "member_email",
            "member_new",
        ] {
            licence.expr_as(null().cast_as("boolean"), name);
        }
        let mut holder = Query::select();
        holder.expr("holder").from("holders");
        for _ in 0..9 {
            holder.expr(null());
        }
        let request = Query::select()
            .expr("request")
            .expr(null())
            .column(("q", "token"))
            .expr(c("q", "user_id").is_not_null())
            .expr(c("by_id", "id").is_not_null())
            .expr(c("by_mail", "id").is_not_null())
            .expr(c("by_mail", "created_at").gte(c("q", "created_at")))
            .expr(c("u", "id").equals(("q", "user_id")))
            .expr(Expr::from(Func::lower(c("u", "email"))).eq(c("q", "email")))
            .expr(c("u", "created_at").gte(c("q", "created_at")))
            .from_as("requests", "q")
            .join_as(CrossJoin, "scope", "s", Expr::val(true))
            .join_as(
                LeftJoin,
                "holders",
                "by_id",
                c("by_id", "id").equals(("q", "user_id")),
            )
            .join_as(
                LeftJoin,
                "holders",
                "by_mail",
                c("q", "user_id")
                    .is_null()
                    .and(c("by_mail", "email").equals(("q", "email"))),
            )
            .join_as(
                LeftJoin,
                ("auth", "users"),
                "u",
                c("u", "id").equals(("s", "member_id")).and(
                    c("q", "user_id")
                        .is_null()
                        .or(c("u", "id").equals(("q", "user_id"))),
                ),
            )
            .take();
        let cte = |name, query| {
            CommonTableExpression::new()
                .table_name(name)
                .materialized(true)
                .query(query)
                .to_owned()
        };
        licence
            .union(UnionType::All, holder)
            .union(UnionType::All, request)
            .with_cte(
                WithClause::new()
                    .cte(cte("scope", scope))
                    .cte(cte("holders", holders))
                    .cte(cte("requests", requests))
                    .to_owned(),
            )
            .take()
    }
}
static SEATS: std::sync::LazyLock<crate::RenderedProjection> = std::sync::LazyLock::new(|| {
    crate::RenderedProjection::new("academy_seat_facts", seats::reader())
});

mod administration {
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
            .and(
                Expr::col(("a", "admin"))
                    .or(Expr::not(role_overlap(Expr::col(("roles", "names"))))),
            );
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
            .and(
                Expr::col(("a", "admin"))
                    .or(Expr::not(role_overlap(Expr::col(("roles", "names"))))),
            )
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
}
#[path = "academy/assignment.rs"]
mod assignment;
mod boundaries {
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait,
        JoinType::{CrossJoin, InnerJoin},
        Order, Query, SelectStatement, UnionType, WithClause,
    };

    fn edge(field: &'static str, order: Order) -> Expr {
        Expr::from(
            Query::select()
                .column(field)
                .from("slots")
                .order_by(field, order)
                .limit(1)
                .take(),
        )
    }

    fn busy(table: &'static str, owner: &'static str, filter: Expr) -> SelectStatement {
        Query::select()
            .expr(Expr::val(false))
            .columns([("x", "starts_at"), ("x", "ends_at")])
            .from_as(("private", "academy_staff_target"), "t")
            .join_as(
                InnerJoin,
                ("public", table),
                "x",
                Expr::col(("x", owner)).equals(("t", "instructor_id")),
            )
            .join_as(CrossJoin, "bounds", "b", Expr::val(true))
            .and_where(filter)
            .and_where(Expr::col(("x", "starts_at")).lt(Expr::col(("b", "hi"))))
            .and_where(Expr::col(("x", "ends_at")).gt(Expr::col(("b", "lo"))))
            .take()
    }

    pub(super) fn academy_staff_boundaries() -> SelectStatement {
        let slots = Query::select()
            .columns(["starts_at", "ends_at"])
            .from(("private", "academy_staff_slots"))
            .take();
        let bounds = Query::select()
            .expr_as(edge("starts_at", Order::Asc), "lo")
            .expr_as(edge("ends_at", Order::Desc), "hi")
            .take();
        let windows = Query::select()
            .expr_as(Expr::val(true), "course_slot")
            .columns(["starts_at", "ends_at"])
            .from("slots")
            .unions([
                (
                    UnionType::All,
                    busy(
                        "assignment_sessions",
                        "lecturer_id",
                        Expr::col(("x", "released_at")).is_null(),
                    ),
                ),
                (
                    UnionType::All,
                    busy("personal_events", "user_id", Expr::val(true)),
                ),
                (
                    UnionType::All,
                    busy(
                        "lecturer_availability",
                        "user_id",
                        Expr::col(("x", "kind")).eq("unavailable"),
                    ),
                ),
            ])
            .take();
        let with = WithClause::new()
            .cte(
                CommonTableExpression::new()
                    .table_name("slots")
                    .materialized(true)
                    .query(slots)
                    .to_owned(),
            )
            .cte(
                CommonTableExpression::new()
                    .table_name("bounds")
                    .query(bounds)
                    .to_owned(),
            )
            .cte(
                CommonTableExpression::new()
                    .table_name("windows")
                    .query(windows)
                    .to_owned(),
            )
            .to_owned();
        let close = Query::select()
            .expr(Expr::val(false))
            .column(("w", "ends_at"))
            .take();
        let endpoints = Query::select()
            .expr_as(Expr::val(true), "opening")
            .expr_as(Expr::col(("w", "starts_at")), "boundary_at")
            .union(UnionType::All, close)
            .take();
        Query::select()
            .columns([("w", "course_slot"), ("e", "opening"), ("e", "boundary_at")])
            .from_as("windows", "w")
            .join_lateral(InnerJoin, endpoints, "e", Expr::val(true))
            .and_where(Expr::col(("w", "starts_at")).ne(Expr::col(("w", "ends_at"))))
            // Replaced by the installer with the approved staffing query predicate.
            .and_where(Expr::custom_keyword("__BOUNDARY_PREDICATE__"))
            .with_cte(with)
            .take()
    }

    #[test]
    fn staff_boundaries_keep_one_slots_snapshot_and_unquoted_predicate_pin() {
        let sql = academy_staff_boundaries().to_string(sea_query::PostgresQueryBuilder);
        let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(sql.contains(r#""slots" AS MATERIALIZED"#));
        assert_eq!(sql.matches("academy_staff_slots").count(), 1);
        assert!(sql.contains("AND __BOUNDARY_PREDICATE__"));
    }
}
#[path = "academy/reporting.rs"]
mod reporting;
#[path = "academy/write.rs"]
mod write;

pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("academy_actor", administration::academy_actor()),
    built_view!(
        "academy_organisations",
        administration::academy_organisations()
    ),
    built_view!("academy_members", administration::academy_members()),
    built_view!(
        "academy_member_assignments",
        administration::academy_member_assignments()
    ),
    built_view!("academy_role_target", administration::academy_role_target()),
    built_view!(
        "academy_licence_limits",
        administration::academy_licence_limits()
    ),
    Projection::built("academy_seat_facts", &SEATS),
    built_view!(
        "academy_archive_courses",
        administration::academy_archive_courses()
    ),
    built_view!(
        "academy_stored_sizes",
        administration::academy_stored_sizes()
    ),
    built_view!(
        "academy_archive_sessions",
        administration::academy_archive_sessions()
    ),
    built_view!(
        "academy_draft_templates",
        administration::academy_draft_templates()
    ),
    built_view!("academy_target_course", assignment::academy_target_course()),
    built_view!("academy_target_draft", assignment::academy_target_draft()),
    built_view!("academy_draft_slots", assignment::academy_draft_slots()),
    built_view!(
        "academy_publication_rows",
        assignment::academy_publication_rows()
    ),
    built_view!("academy_capacity_rows", assignment::academy_capacity_rows()),
    built_view!("academy_candidates", assignment::academy_candidates()),
    built_view!("academy_staff_target", assignment::academy_staff_target()),
    built_view!("academy_staff_link", assignment::academy_staff_link()),
    built_view!("academy_staff_profile", assignment::academy_staff_profile()),
    built_view!("academy_staff_slots", assignment::academy_staff_slots()),
    built_view!(
        "academy_staff_boundaries",
        boundaries::academy_staff_boundaries()
    ),
    built_view!(
        "academy_assignment_previous",
        assignment::academy_assignment_previous()
    ),
    built_view!(
        "academy_assignment_other_request",
        assignment::academy_assignment_other_request()
    ),
    built_view!(
        "academy_staff_chat_facts",
        assignment::academy_staff_chat_facts()
    ),
    built_view!(
        "academy_reporting_course",
        reporting::academy_reporting_course()
    ),
    built_view!(
        "academy_reporting_people",
        reporting::academy_reporting_people()
    ),
    built_view!(
        "academy_reporting_attendance",
        reporting::academy_reporting_attendance()
    ),
    built_view!(
        "academy_reporting_completion",
        reporting::academy_reporting_completion()
    ),
    built_view!(
        "academy_reporting_sessions",
        reporting::academy_reporting_sessions()
    ),
    built_view!("academy_chat_course", reporting::academy_chat_course()),
    built_view!("academy_chat_seed", reporting::academy_chat_seed()),
    built_view!(
        "academy_timetable_slots",
        reporting::academy_timetable_slots()
    ),
];
