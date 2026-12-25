//! Optional offline provisioning. Invoke in a migration transaction only after
//! deploying the accounts worker. Never use a PostgREST or portal login.
use std::io::{self, Write};

use crate::commands::{setting, setting_uuid};
use crate::worker_login;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
mod views {
    use sea_query::{PostgresQueryBuilder, Query};
    use std::io::{self, Write};

    mod accounts {
        use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

        pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
            let reserve = Query::select()
                .columns([
                    "id",
                    "installation_id",
                    "actor_id",
                    "request_id",
                    "email",
                    "display_name",
                    "role",
                    "organisation_id",
                    "mode",
                    "company_invitation",
                    "delivery_course_bound",
                    "delivery_course_id",
                ])
                .from(("private", "academy_account_requests"))
                .and_where(Expr::col("role").eq("participant"))
                .and_where(Expr::col("mode").eq("invite"))
                .and_where(Expr::col("company_invitation"))
                .and_where(Expr::col("delivery_course_bound"))
                .and_where(
                    Expr::tuple([
                        Expr::col("installation_id"),
                        Expr::col("actor_id"),
                        Expr::col("request_id"),
                        Expr::col("email"),
                        Expr::col("organisation_id"),
                        Expr::col("delivery_course_id"),
                    ])
                    .in_subquery(
                        Query::select()
                            .columns([
                                "installation_id",
                                "actor",
                                "request_id",
                                "mail",
                                "org",
                                "course",
                            ])
                            .from(("private", "identity_scope"))
                            .and_where(Expr::col("op").eq("reserve"))
                            .take(),
                    ),
                )
                .take();
            let user_scope = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "identity_scope"), "s")
                .and_where(
                    Expr::col(("users", "id"))
                        .is_in([Expr::col(("s", "actor")), Expr::col(("s", "target"))])
                        .or(Expr::col(("s", "op"))
                            .is_in(["reserve", "academy", "reject"])
                            .and(
                                Expr::from(Func::cust("lower").arg(Expr::col(("users", "email"))))
                                    .eq(Expr::col(("s", "mail"))),
                            )),
                )
                .take();
            let users = Query::select()
                .columns([
                    ("users", "id"),
                    ("users", "email"),
                    ("users", "email_confirmed_at"),
                    ("users", "created_at"),
                ])
                .expr_as(Expr::val(true), "lock_only")
                .from(("auth", "users"))
                .and_where(Expr::exists(user_scope))
                .take();
            let profile_scope = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "identity_scope"), "s")
                .and_where(
                    Expr::col(("profiles", "id"))
                        .is_in([Expr::col(("s", "actor")), Expr::col(("s", "target"))]),
                )
                .take();
            let profile = Query::select()
                .columns([
                    ("profiles", "id"),
                    ("profiles", "active"),
                    ("profiles", "display_name"),
                    ("profiles", "luminovia_user_id"),
                ])
                .from(("public", "profiles"))
                .and_where(Expr::exists(profile_scope))
                .take();
            let role_scope = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "identity_scope"), "s")
                .and_where(
                    Expr::col(("user_roles", "user_id"))
                        .is_in([Expr::col(("s", "actor")), Expr::col(("s", "target"))]),
                )
                .take();
            let roles = Query::select()
                .columns([("user_roles", "user_id"), ("user_roles", "role")])
                .expr_as(Expr::val(true), "lock_only")
                .from(("public", "user_roles"))
                .and_where(Expr::exists(role_scope))
                .take();
            vec![
                (
                    "reserve",
                    reserve,
                    "select(id),insert(installation_id,actor_id,request_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id)",
                ),
                ("users", users, "select,update(lock_only)"),
                ("profile", profile, "select,update(display_name)"),
                ("roles", roles, "select,update(lock_only)"),
            ]
        }
    }
    mod admission {
        use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

        fn scope_value(field: &'static str) -> SelectStatement {
            Query::select()
                .column(field)
                .from(("private", "identity_scope"))
                .take()
        }

        pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
            let academy = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "academy_account_requests"), "a")
                .and_where(Expr::col(("a", "id")).equals(("s", "request_id")))
                .and_where(Expr::col(("a", "installation_id")).equals(("s", "installation_id")))
                .and_where(Expr::col(("a", "actor_id")).equals(("s", "actor")))
                .and_where(Expr::col(("a", "status")).eq("reserved"))
                .and_where(Expr::col(("a", "role")).equals(("user_roles", "role")))
                .and_where(
                    Func::cust("pg_catalog.lower")
                        .arg(Expr::col(("u", "email")))
                        .eq(Expr::col(("a", "email"))),
                )
                .and_where(Expr::col(("u", "created_at")).gte(Expr::col(("a", "created_at"))))
                .take();
            let creation = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "account_creation_requests"), "c")
                .and_where(Expr::col(("c", "id")).equals(("s", "request_id")))
                .and_where(Expr::col(("c", "actor_id")).equals(("s", "actor")))
                .and_where(Expr::col(("c", "status")).eq("reserved"))
                .and_where(Expr::col(("c", "requested_role")).equals(("user_roles", "role")))
                .and_where(
                    Func::cust("pg_catalog.lower")
                        .arg(Expr::col(("u", "email")))
                        .eq(Expr::col(("c", "email"))),
                )
                .take();
            let invitation = Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "invitation_requests"), "i")
                .and_where(Expr::col(("i", "id")).equals(("s", "invitation")))
                .and_where(Expr::col(("i", "actor_id")).equals(("s", "actor")))
                .and_where(Expr::col(("i", "status")).eq("reserved"))
                .and_where(Expr::col(("i", "requested_role")).equals(("user_roles", "role")))
                .and_where(
                    Func::cust("pg_catalog.lower")
                        .arg(Expr::col(("u", "email")))
                        .eq(Expr::col(("i", "email"))),
                )
                .take();
            let assign_authorized = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "identity_scope"), "s")
                .join_as(
                    JoinType::InnerJoin,
                    ("auth", "users"),
                    "u",
                    Expr::col(("u", "id")).equals(("s", "target")),
                )
                .and_where(Expr::col(("user_roles", "user_id")).equals(("s", "target")))
                .and_where(
                    Expr::col(("s", "op"))
                        .eq("academy")
                        .and(Expr::exists(academy))
                        .or(Expr::col(("s", "op"))
                            .eq("creation")
                            .and(Expr::exists(creation)))
                        .or(Expr::col(("s", "op"))
                            .eq("invitation")
                            .and(Expr::exists(invitation))),
                )
                .take();
            let assign = Query::select()
                .columns(["user_id", "role"])
                .from(("public", "user_roles"))
                .and_where(Expr::col("role").is_in([
                    "admin",
                    "management",
                    "senior_lecturer",
                    "lecturer",
                    "client",
                    "participant",
                    "guest",
                ]))
                .and_where(Expr::exists(assign_authorized))
                .take();

            let org = Query::select()
                .column("id")
                .expr_as(Expr::val(true), "lock_only")
                .from(("public", "organisations"))
                .and_where(Expr::col("archived_at").is_null())
                .and_where(Expr::col("id").in_subquery(scope_value("org")))
                .take();
            let course = Query::select()
                .columns(["id", "organisation_id"])
                .expr_as(Expr::val(true), "lock_only")
                .from(("public", "course_runs"))
                .and_where(Expr::col("archived_at").is_null())
                .and_where(
                    Expr::col("id").in_subquery(
                        Query::select()
                            .column("course")
                            .from(("private", "identity_scope"))
                            .and_where(Expr::col("op").is_in(["reserve", "academy"]))
                            .take(),
                    ),
                )
                .take();
            let class = Query::select()
                .columns(["id", "organisation_id"])
                .expr_as(Expr::val(true), "lock_only")
                .from(("private", "course_classes"))
                .and_where(
                    Expr::col("organisation_id").in_subquery(
                        Query::select()
                            .column("org")
                            .from(("private", "identity_scope"))
                            .and_where(Expr::col("op").is_in(["invitation", "creation"]))
                            .take(),
                    ),
                )
                .take();

            vec![
                ("assign", assign, "insert"),
                ("org", org, "select,update(lock_only)"),
                ("course", course, "select,update(lock_only)"),
                ("class", class, "select,update(lock_only)"),
            ]
        }
    }
    mod facts {
        use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
        use sea_query::extension::postgres::PgBinOper;
        use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

        fn c(alias: &'static str, field: &'static str) -> Expr {
            Expr::col((alias, field))
        }
        pub(super) fn authority() -> SelectStatement {
            Query::select()
                .columns([("r", "role"), ("p", "permission")])
                .from_as(("public", "user_roles"), "r")
                .join_as(
                    InnerJoin,
                    ("public", "role_permissions"),
                    "p",
                    c("p", "role").equals(("r", "role")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "identity_scope"),
                    "s",
                    c("s", "actor").equals(("r", "user_id")),
                )
                .take()
        }
        pub(super) fn setup() -> SelectStatement {
            Query::select()
                .expr_as(Expr::val(true), "pending")
                .from_as(("private", "account_password_setup"), "p")
                .join_as(
                    InnerJoin,
                    ("private", "identity_scope"),
                    "s",
                    c("s", "actor").equals(("p", "user_id")),
                )
                .take()
        }
        pub(super) fn licence() -> SelectStatement {
            Query::select()
                .columns([("l", "starts_at"), ("l", "expires_at")])
                .expr_as(
                    c("l", "terms").binary(PgBinOper::CastJsonField, "release_commit"),
                    "licensed",
                )
                .expr_as(c("a", "release_commit"), "installed")
                .from_as(("private", "installation_verified_licence"), "l")
                .join_as(
                    InnerJoin,
                    ("private", "academy_course_access"),
                    "a",
                    c("a", "installation_id").equals(("l", "installation_id")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "identity_scope"),
                    "s",
                    c("s", "installation_id").equals(("l", "installation_id")),
                )
                .and_where(c("s", "edition").ne("internal"))
                .take()
        }
        pub(super) fn recent() -> SelectStatement {
            let own = c("q", "actor_id").equals(("s", "actor"));
            let destination = c("q", "email").equals(("s", "mail"));
            let local = c("q", "installation_id").equals(("s", "installation_id"));
            let cutoff = Expr::from(Func::cust("statement_timestamp"))
                .sub(Func::cust("make_interval").args([0, 0, 0, 0, 1].map(Expr::val)));
            let visible = c("q", "created_at")
                .gt(cutoff)
                .and(own.clone().or(destination.clone()).or(local.clone()))
                .or(destination
                    .clone()
                    .and(c("q", "status").is_in(["reserved", "cleanup"])));
            Query::select()
                .expr_as(own, "own")
                .expr_as(destination, "destination")
                .expr_as(local, "local_installation")
                .columns([("q", "created_at"), ("q", "mode"), ("q", "status")])
                .from_as(("private", "academy_account_requests"), "q")
                .join_as(
                    CrossJoin,
                    ("private", "identity_scope"),
                    "s",
                    Expr::val(true),
                )
                .and_where(c("s", "op").eq("reserve"))
                .and_where(visible)
                .take()
        }
        pub(super) fn pending() -> SelectStatement {
            Query::select()
                .columns([("m", "invitation_id"), ("m", "link_request_id")])
                .expr_as(c("i", "status"), "invitation_status")
                .column(("i", "created_at"))
                .expr_as(c("l", "status"), "link_status")
                .column(("l", "expires_at"))
                .from_as(("private", "company_participant_memberships"), "m")
                .join_as(
                    InnerJoin,
                    ("private", "identity_scope"),
                    "s",
                    c("s", "org")
                        .equals(("m", "organisation_id"))
                        .and(c("s", "target").equals(("m", "user_id"))),
                )
                .join_as(
                    LeftJoin,
                    ("public", "invitation_requests"),
                    "i",
                    c("i", "id")
                        .equals(("m", "invitation_id"))
                        .and(c("i", "requested_role").eq("participant")),
                )
                .join_as(
                    LeftJoin,
                    ("private", "company_participant_link_requests"),
                    "l",
                    c("l", "id").equals(("m", "link_request_id")),
                )
                .and_where(c("s", "op").eq("creation"))
                .take()
        }
    }
    mod membership {
        use sea_query::{Expr, ExprTrait, Query, SelectStatement};

        pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
            let client = Expr::exists(
                Query::select()
                    .from_as(("private", "identity_scope"), "s")
                    .and_where(
                        Expr::col(("s", "org"))
                            .equals(("client_organisation_memberships", "organisation_id")),
                    )
                    .and_where(
                        Expr::col(("client_organisation_memberships", "user_id"))
                            .is_in([Expr::col(("s", "actor")), Expr::col(("s", "target"))]),
                    )
                    .to_owned(),
            );
            let membership = Expr::tuple([Expr::col("organisation_id"), Expr::col("user_id")])
                .in_subquery(
                    Query::select()
                        .columns(["org", "target"])
                        .from(("private", "identity_scope"))
                        .and_where(Expr::col("op").is_in(["creation", "academy", "invitation"]))
                        .to_owned(),
                );
            let link = Expr::tuple([
                Expr::col("organisation_id"),
                Expr::col("requested_by"),
                Expr::col("target_user_id"),
            ])
            .in_subquery(
                Query::select()
                    .columns(["org", "actor", "target"])
                    .from(("private", "identity_scope"))
                    .and_where(Expr::col("op").is_in(["creation", "academy"]))
                    .to_owned(),
            );
            vec![
                (
                    "client",
                    select(
                        "public",
                        "client_organisation_memberships",
                        &["user_id", "organisation_id", "removed_at"],
                        client,
                    ),
                    "select,insert(user_id,organisation_id),update(removed_at)",
                ),
                (
                    "membership",
                    select(
                        "private",
                        "company_participant_memberships",
                        &[
                            "organisation_id",
                            "user_id",
                            "status",
                            "link_request_id",
                            "invitation_id",
                            "invited_by",
                            "class_id",
                            "joined_at",
                            "removed_at",
                            "version",
                        ],
                        membership,
                    ),
                    "select,insert,update(status,link_request_id,invitation_id,invited_by,class_id,joined_at,removed_at,version)",
                ),
                (
                    "link",
                    select(
                        "private",
                        "company_participant_link_requests",
                        &[
                            "id",
                            "organisation_id",
                            "requested_by",
                            "request_id",
                            "luminovia_user_id",
                            "target_user_id",
                            "status",
                            "expires_at",
                        ],
                        link,
                    ),
                    "select,insert(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)",
                ),
            ]
        }

        fn select(
            schema: &'static str,
            table: &'static str,
            columns: &[&'static str],
            restriction: Expr,
        ) -> SelectStatement {
            Query::select()
                .columns(columns.iter().copied())
                .from((schema, table))
                .and_where(restriction)
                .to_owned()
        }

        pub(super) fn audit() -> Expr {
            Expr::col("actor_id")
                .in_subquery(
                    Query::select()
                        .column("actor")
                        .from(("private", "identity_scope"))
                        .to_owned(),
                )
                .and(Expr::col("action").is_in([
                    "account.created",
                    "invitation.sent",
                    "invitation.failed",
                    "academy.account.created",
                    "company.participant_placement_saved",
                ]))
        }
    }
    mod requests {
        //! Typed request and lock projections for the identity worker.
        use sea_query::{Expr, ExprTrait, Query, SelectStatement};

        fn lock_column(query: SelectStatement, grant: &'static str) -> SelectStatement {
            if grant.contains("lock_only") {
                let mut query = query;
                query.expr_as(Expr::val(true), "lock_only");
                query.take()
            } else {
                query
            }
        }

        pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
            let pin_grant = "select,update(lock_only)";
            let pin = lock_column(
                Query::select()
                    .column("installation_id")
                    .from(("private", "installation_identity"))
                    .and_where(Expr::col("singleton"))
                    .and_where(
                        Expr::col("installation_id").in_subquery(
                            Query::select()
                                .column("installation_id")
                                .from(("private", "identity_scope"))
                                .take(),
                        ),
                    )
                    .take(),
                pin_grant,
            );

            let semaphore = Query::select()
                .column("revision")
                .from(("private", "academy_seat_revision"))
                .and_where(Expr::col("singleton"))
                .and_where(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from(("private", "identity_scope"))
                        .and_where(Expr::col("op").is_in(["reserve", "academy"]))
                        .take(),
                ))
                .take();

            let platform_grant = "select,update(lock_only)";
            let platform = lock_column(
                Query::select()
                    .column("enabled")
                    .from(("private", "platform_lms_settings"))
                    .and_where(Expr::col("singleton"))
                    .and_where(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from(("private", "identity_scope"))
                            .and_where(Expr::col("op").is_in(["invitation", "creation"]))
                            .take(),
                    ))
                    .take(),
                platform_grant,
            );

            let creation = Query::select()
                .columns([
                    "id",
                    "actor_id",
                    "email",
                    "display_name",
                    "requested_role",
                    "organisation_id",
                    "status",
                    "auth_user_id",
                    "participant_organisation_id",
                    "participant_class_id",
                ])
                .from(("private", "account_creation_requests"))
                .and_where(
                    Expr::col("id").in_subquery(
                        Query::select()
                            .column("request_id")
                            .from(("private", "identity_scope"))
                            .and_where(Expr::col("op").eq("creation"))
                            .take(),
                    ),
                )
                .take();

            let invitation = Query::select()
                .columns([
                    "id",
                    "actor_id",
                    "email",
                    "display_name",
                    "requested_role",
                    "organisation_id",
                    "idempotency_key",
                    "status",
                    "auth_user_id",
                    "completed_at",
                    "delivery_rejected",
                ])
                .from(("public", "invitation_requests"))
                .and_where(
                    Expr::col("id").in_subquery(
                        Query::select()
                            .column("invitation")
                            .from(("private", "identity_scope"))
                            .and_where(Expr::col("op").is_in(["invitation", "claim"]))
                            .take(),
                    ),
                )
                .take();

            let dispatch = Query::select()
                .columns([
                    "id",
                    "invitation_id",
                    "organisation_id",
                    "class_id",
                    "delivery_class_bound",
                    "status",
                ])
                .from(("private", "company_participant_invitation_dispatches"))
                .and_where(
                    Expr::col("id")
                        .in_subquery(
                            Query::select()
                                .column("request_id")
                                .from(("private", "identity_scope"))
                                .and_where(Expr::col("op").is_in(["claim", "dispatch"]))
                                .take(),
                        )
                        .or(Expr::col("invitation_id").in_subquery(
                            Query::select()
                                .column("invitation")
                                .from(("private", "identity_scope"))
                                .and_where(Expr::col("op").eq("invitation"))
                                .take(),
                        )),
                )
                .take();

            let academy = Query::select()
                .columns([
                    ("a", "id"),
                    ("a", "installation_id"),
                    ("a", "actor_id"),
                    ("a", "request_id"),
                    ("a", "email"),
                    ("a", "display_name"),
                    ("a", "role"),
                    ("a", "organisation_id"),
                    ("a", "mode"),
                    ("a", "company_invitation"),
                    ("a", "status"),
                    ("a", "delivery_course_bound"),
                    ("a", "delivery_course_id"),
                    ("a", "delivery_rejected"),
                    ("a", "user_id"),
                    ("a", "created_at"),
                ])
                .from_as(("private", "academy_account_requests"), "a")
                .and_where(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "identity_scope"), "s")
                        .and_where(
                            Expr::col(("s", "installation_id")).equals(("a", "installation_id")),
                        )
                        .and_where(
                            Expr::col(("s", "op"))
                                .is_in(["academy", "reject"])
                                .and(Expr::col(("s", "request_id")).equals(("a", "id")))
                                .or(Expr::col(("s", "op"))
                                    .eq("reserve")
                                    .and(Expr::col(("s", "actor")).equals(("a", "actor_id")))
                                    .and(
                                        Expr::col(("s", "request_id")).equals(("a", "request_id")),
                                    )),
                        )
                        .take(),
                ))
                .take();

            vec![
                ("pin", pin, pin_grant),
                ("semaphore", semaphore, "select,update(revision)"),
                ("platform", platform, platform_grant),
                ("creation", creation, "select,update(status,auth_user_id)"),
                (
                    "invitation",
                    invitation,
                    "select,update(status,auth_user_id,completed_at,delivery_rejected)",
                ),
                ("dispatch", dispatch, "select,update(status)"),
                (
                    "academy",
                    academy,
                    "select,update(status,user_id,delivery_rejected)",
                ),
            ]
        }
    }
    use crate::academy::seats;

    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        for (name, body) in [
            (
                "authority",
                facts::authority().to_string(PostgresQueryBuilder),
            ),
            ("setup", facts::setup().to_string(PostgresQueryBuilder)),
            ("licence", facts::licence().to_string(PostgresQueryBuilder)),
            (
                "seat_facts",
                seats::identity().to_string(PostgresQueryBuilder),
            ),
            ("recent", facts::recent().to_string(PostgresQueryBuilder)),
            ("pending", facts::pending().to_string(PostgresQueryBuilder)),
        ] {
            install_view(out, login, name, &body, "", "select")?;
        }

        for (name, query, permissions) in requests::statements()
            .into_iter()
            .chain(accounts::statements())
            .chain(admission::statements())
            .chain(membership::statements())
        {
            install_view(
                out,
                login,
                name,
                &query.to_string(PostgresQueryBuilder),
                " with local check option",
                permissions,
            )?;
        }

        let restriction = membership::audit();
        crate::audit_producers::IDENTITY.source(out, login, restriction.clone())?;
        let audit = Query::select()
            .columns(["actor_id", "action", "resource_id", "details"])
            .from(("public", "audit_events"))
            .and_where(restriction)
            .to_string(PostgresQueryBuilder);
        install_view(
            out,
            login,
            "audit",
            &audit,
            " with local check option",
            "insert",
        )
    }

    fn install_view(
        out: &mut impl Write,
        login: &str,
        name: &str,
        body: &str,
        check: &str,
        permissions: &str,
    ) -> io::Result<()> {
        writeln!(
            out,
            r#"create or replace view private.identity_{name} with (security_barrier=true) as {body}{check};
 revoke all on private.identity_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.identity_{name} to "{login}";"#
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn seat_facts_keep_shared_ctes_and_per_request_tokens() {
            let sql = seats::identity().to_string(PostgresQueryBuilder);
            assert_eq!(sql.matches("MATERIALIZED").count(), 3);
            assert!(sql.contains("UNION ALL"));
            assert!(sql.contains("gen_random_uuid()"));
        }

        #[test]
        fn membership_keeps_correlated_tenant_and_user() {
            let statements = membership::statements();
            let sql = statements[1].1.to_string(PostgresQueryBuilder);
            assert!(sql.contains(r#"("organisation_id", "user_id") IN (SELECT "org", "target""#));
            assert!(sql.contains("'creation', 'academy', 'invitation'"));
        }
    }
}
/// This projection is also compared to the installed mode via pg_get_viewdef.
/// Keep the column order and the one-argument isolation setting stable.
pub(super) fn scope(login: &str, provision_profiles: bool) -> String {
    let op = setting("luminovia.identity_op");
    let edition = Expr::col(("i", "edition"));
    let mut query = Query::select()
        .columns([("i", "installation_id"), ("i", "edition")])
        .expr_as(op.clone(), "op")
        .take();
    for (field, key) in [
        ("request_id", "luminovia.identity_request"),
        ("invitation", "luminovia.identity_invite"),
        ("actor", "luminovia.identity_actor"),
        ("target", "luminovia.identity_user"),
        ("org", "luminovia.identity_org"),
        ("course", "luminovia.identity_course"),
    ] {
        query.expr_as(setting_uuid(key), field);
    }
    query
        .expr_as(setting("luminovia.identity_mail"), "mail")
        .expr_as(provision_profiles, "provision_profiles")
        .from_as(("private", "installation_identity"), "i")
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::custom_keyword("SESSION_USER").eq(Expr::val(login).cast_as("name")))
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(
            Func::cust("pg_catalog.current_setting")
                .arg("transaction_isolation")
                .eq("serializable"),
        )
        .and_where(
            Expr::col(("i", "installation_id")).eq(setting_uuid("luminovia.identity_installation")),
        )
        .and_where(
            edition
                .clone()
                .eq("internal")
                .and(
                    op.clone()
                        .is_in(["creation", "invitation", "claim", "dispatch"]),
                )
                .or(edition
                    .ne("internal")
                    .and(op.is_in(["academy", "reject", "reserve"]))),
        )
        .to_string(PostgresQueryBuilder)
}

fn placement(table: &str, trigger: &str, function: &str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("pg_catalog", "pg_trigger"))
            .and_where(Expr::col("tgrelid").eq(Expr::val(table).cast_as("regclass")))
            .and_where(Expr::col("tgname").eq(trigger))
            .and_where(Expr::col("tgfoid").eq(Expr::val(function).cast_as("regprocedure")))
            .and_where(Expr::col("tgenabled").eq("O"))
            .take(),
    )
}

pub(crate) fn service_views(
    out: &mut impl Write,
    login: &str,
    provision_profiles: bool,
) -> io::Result<()> {
    worker_login::validate_login(login)
        .map_err(|e| io::Error::new(e.kind(), "invalid identity worker login"))?;
    if !provision_profiles {
        super::profile_handoff::require_signup(out)?;
    }
    let scope = scope(login, provision_profiles);
    let role = crate::trigger_verification::role_check(
        login,
        Expr::exists(worker_login::standalone(login)),
    );
    let triggers = crate::trigger_verification::role_check(
        login,
        placement(
            "private.account_creation_requests",
            "account_creation_participant_placement",
            "private.finalise_participant_placement()",
        )
        .and(placement(
            "private.company_participant_memberships",
            "company_participant_class_origin",
            "private.resolve_invited_participant_class()",
        )),
    );
    writeln!(
        out,
        r#"{role};
{triggers};
 grant usage on schema private to "{login}";
 create or replace view private.identity_scope with (security_barrier=true) as {scope};
 revoke all on private.identity_scope from public,anon,authenticated,service_role;
 grant select on private.identity_scope to "{login}";"#
    )?;
    views::install(out, login)?;
    super::role_admission::identity(out, login)?;
    super::password_facts::install(out, login)?;
    // Preserve all legacy paths. The dedicated login owns the two placement
    // transitions in Rust only when the exact tenant and target are bound.
    writeln!(
        out,
        r#"create or replace trigger account_creation_participant_placement after update of status on private.account_creation_requests for each row
 when (old.status='reserved' and new.status='created' and new.participant_organisation_id is not null and
 not coalesce(session_user='{login}'::name and current_user=session_user and current_setting('luminovia.identity_op',true)='creation'
 and new.id::text=current_setting('luminovia.identity_request',true) and new.auth_user_id::text=current_setting('luminovia.identity_user',true)
 and new.participant_organisation_id::text=current_setting('luminovia.identity_org',true),false))
 execute function private.finalise_participant_placement();
 create or replace trigger company_participant_class_origin before insert or update of status,invitation_id on private.company_participant_memberships for each row
 when (not coalesce(session_user='{login}'::name and current_user=session_user and current_setting('luminovia.identity_op',true)='invitation'
 and new.status='pending' and new.invitation_id::text=current_setting('luminovia.identity_invite',true)
 and new.user_id::text=current_setting('luminovia.identity_user',true) and new.organisation_id::text=current_setting('luminovia.identity_org',true),false))
 execute function private.resolve_invited_participant_class();"#
    )
}
