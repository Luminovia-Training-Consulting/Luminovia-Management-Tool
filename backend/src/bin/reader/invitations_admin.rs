//! Signed reservations only. Delivery credentials, claims and completion are
//! intentionally absent. All queries are bound to an actor and request path.
use super::{Projection, commands::Commands};
use crate::commands::{setting, setting_uuid};
use sea_query::Expr;

mod history {
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{CrossJoin, InnerJoin},
        Query, SelectStatement, UnionType,
    };

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }

    pub(super) fn invite_retry_scope() -> SelectStatement {
        Query::select()
            .columns([("d", "status"), ("d", "delivery_class_bound")])
            .expr_as(c("d", "class_id").is_not_null(), "has_class")
            .from_as(
                ("private", "company_participant_invitation_dispatches"),
                "d",
            )
            .join_as(
                InnerJoin,
                ("private", "account_invite_actor"),
                "a",
                c("d", "invitation_id")
                    .equals(("a", "source_id"))
                    .and(c("d", "organisation_id").equals(("a", "org"))),
            )
            .and_where(c("a", "path").eq("/rpc/reserve_invitation_delivery_retry"))
            .and_where(c("a", "manage"))
            .and_where(c("a", "mail"))
            .take()
    }

    pub(super) fn invite_address_taken() -> SelectStatement {
        let addresses = Query::select()
            .column("address")
            .from(("private", "invite_company"))
            .union(
                UnionType::All,
                Query::select()
                    .column("address")
                    .from(("private", "invite_academy"))
                    .take(),
            )
            .take();
        let pending = Query::select()
            .expr(true)
            .from_as(("public", "invitation_requests"), "r")
            .join_as(
                InnerJoin,
                ("private", "invite_company"),
                "a",
                c("r", "email").equals(("a", "address")),
            )
            .and_where(c("r", "superseded_at").is_null())
            .take();
        Query::select()
            .expr_as(Expr::val(true), "taken")
            .from_as(("auth", "users"), "u")
            .and_where(Func::lower(c("u", "email")).in_subquery(addresses))
            .union(UnionType::All, pending)
            .take()
    }

    pub(super) fn invite_academy_activity() -> SelectStatement {
        let cutoff = Expr::from(Func::cust("pg_catalog.statement_timestamp"))
            .sub(Func::cust("pg_catalog.make_interval").args([0, 0, 0, 0, 1].map(Expr::val)));
        let own = c("r", "actor_id").equals(("a", "id"));
        let destination = c("r", "email").equals(("a", "address"));
        let local = c("r", "installation_id").equals(("a", "installation_id"));
        Query::select()
            .expr_as(own.clone(), "own")
            .expr_as(destination.clone(), "destination")
            .expr_as(local.clone(), "local_installation")
            .columns([("r", "mode"), ("r", "status"), ("r", "created_at")])
            .from_as(("private", "academy_account_requests"), "r")
            .join_as(
                CrossJoin,
                ("private", "invite_academy"),
                "a",
                Expr::val(true),
            )
            .and_where(
                c("r", "created_at")
                    .gt(cutoff)
                    .and(own.or(local).or(destination.clone()))
                    .or(destination.and(c("r", "status").is_in(["reserved", "cleanup"]))),
            )
            .take()
    }

    pub(super) fn retry_access() -> Expr {
        c("a", "path")
            .eq("/rpc/reserve_invitation_delivery_retry")
            .and(c("a", "mail"))
    }

    pub(super) fn reservation_access() -> Expr {
        c("a", "manage").and(
            c("a", "path")
                .eq("/rpc/reserve_account_invitation")
                .or(retry_access()),
        )
    }

    pub(super) fn invite_previous() -> SelectStatement {
        let own = c("r", "actor_id").equals(("a", "id"));
        let same = c("r", "idempotency_key").equals(("a", "request_key"));
        let retry = c("r", "retry_of").equals(("a", "source_id"));
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "status"),
                ("r", "email"),
                ("r", "requested_role"),
                ("r", "organisation_id"),
                ("r", "display_name"),
            ])
            .expr_as(own.clone(), "own")
            .expr_as(same.clone(), "same_key")
            .expr_as(retry.clone(), "replacement")
            .column(("r", "superseded_at"))
            .from_as(("public", "invitation_requests"), "r")
            .join_as(
                CrossJoin,
                ("private", "account_invite_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(reservation_access())
            .and_where(
                own.and(same)
                    .or(c("r", "email")
                        .equals(("a", "address"))
                        .and(c("r", "superseded_at").is_null()))
                    .or(retry),
            )
            .take()
    }

    pub(super) fn invite_recent() -> SelectStatement {
        let cutoff = Expr::from(Func::cust("pg_catalog.now"))
            .sub(Func::cust("pg_catalog.make_interval").args([0, 0, 0, 0, 0, 15].map(Expr::val)));
        Query::select()
            .column(("r", "created_at"))
            .from_as(("public", "invitation_requests"), "r")
            .join_as(
                InnerJoin,
                ("private", "account_invite_actor"),
                "a",
                c("a", "id").equals(("r", "actor_id")),
            )
            .and_where(c("a", "manage"))
            .and_where(c("r", "created_at").gt(cutoff))
            .take()
    }

    #[test]
    fn retry_history_preserves_time_bounds_and_nullable_ownership_facts() {
        let activity = invite_academy_activity().to_string(sea_query::PostgresQueryBuilder);
        assert!(
            activity.contains("make_interval(0, 0, 0, 0, 1)")
                && activity.contains("'reserved', 'cleanup'")
        );
        let recent = invite_recent().to_string(sea_query::PostgresQueryBuilder);
        assert!(recent.contains("make_interval(0, 0, 0, 0, 0, 15)"));
        let prior = invite_previous().to_string(sea_query::PostgresQueryBuilder);
        assert!(prior.contains(r#""r"."retry_of" = "a"."source_id" AS "replacement""#));
    }
}
mod scope {
    use crate::commands::path;
    use crate::reader_scope::grant;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn account_invite_actor() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("i", "edition"), ("i", "enabled")])
            .expr_as(path(), "path")
            .expr_as(super::invite_key(), "request_key")
            .expr_as(super::invite_source(), "source_id")
            .expr_as(super::invite_org(), "org")
            .expr_as(super::invite_address(), "address")
            .expr_as(
                grant("users.manage").and(grant("users.roles.manage")),
                "manage",
            )
            .expr_as(grant("finance.gross.read"), "finance")
            .expr_as(grant("courses.manage"), "courses")
            .expr_as(grant("organisations.manage"), "organisations")
            .expr_as(grant("mail.settings.manage"), "mail")
            .expr_as(role("admin"), "admin")
            .expr_as(role("management"), "management")
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_lms_clients"), "client")
                        .and_where(Expr::col(("client", "organisation_id")).eq(super::invite_org()))
                        .take(),
                ),
                "client",
            )
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "operational")))
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .and_where(path().is_in([
                "/rpc/reserve_account_creation",
                "/rpc/reserve_participant_account_creation",
                "/rpc/reserve_account_invitation",
                "/rpc/reserve_company_participant_invitation",
                "/rpc/reserve_class_participant_invitation",
                "/rpc/reserve_invitation_delivery_retry",
            ]))
            .take()
    }

    pub(super) fn invite_company() -> SelectStatement {
        Query::select()
            .columns([
                ("a", "id"),
                ("a", "edition"),
                ("a", "enabled"),
                ("a", "path"),
                ("a", "request_key"),
                ("a", "source_id"),
                ("a", "org"),
                ("a", "address"),
                ("a", "manage"),
                ("a", "finance"),
                ("a", "courses"),
                ("a", "organisations"),
                ("a", "mail"),
                ("a", "admin"),
                ("a", "management"),
                ("a", "client"),
            ])
            .from_as(("private", "account_invite_actor"), "a")
            .and_where(
                Expr::col(("a", "enabled")).and(
                    Expr::col(("a", "path"))
                        .eq("/rpc/reserve_participant_account_creation")
                        .and(Expr::col(("a", "manage")))
                        .and(Expr::col(("a", "courses")))
                        .or(Expr::col(("a", "path"))
                            .eq("/rpc/reserve_class_participant_invitation")
                            .and(Expr::col(("a", "courses")).or(Expr::col(("a", "client")))))
                        .or(Expr::col(("a", "path"))
                            .eq("/rpc/reserve_company_participant_invitation")
                            .and(
                                Expr::col(("a", "courses"))
                                    .or(Expr::col(("a", "client")))
                                    .or(Expr::col(("a", "organisations"))),
                            ))
                        .or(Expr::col(("a", "path"))
                            .eq("/rpc/reserve_invitation_delivery_retry")
                            .and(
                                Expr::col(("a", "manage"))
                                    .and(Expr::col(("a", "mail")))
                                    .and(
                                        Expr::col(("a", "courses")).or(Expr::col(("a", "client"))),
                                    ),
                            )),
                ),
            )
            .take()
    }

    pub(super) fn invite_academy() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("a", "admin"), ("p", "installation_id")])
            .expr_as(super::invite_key(), "request_key")
            .expr_as(super::invite_source(), "source_id")
            .expr_as(super::invite_org(), "org")
            .expr_as(super::invite_address(), "address")
            .from_as(("private", "academy_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "installation_identity"),
                "p",
                Expr::col(("p", "singleton")),
            )
            .and_where(Expr::col(("a", "administrator")))
            .and_where(
                Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                    .lt(Expr::col(("a", "expires_at"))),
            )
            .and_where(
                path().eq("/rpc/reserve_academy_account").or(path()
                    .eq("/rpc/academy_reserve_invitation_delivery_retry")
                    .and(Expr::col(("a", "admin")))
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("public", "role_permissions"), "rp")
                            .and_where(Expr::col(("rp", "role")).eq("admin"))
                            .and_where(Expr::col(("rp", "permission")).eq("mail.settings.manage"))
                            .take(),
                    ))),
            )
            .take()
    }

    fn role(role: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_roles"), "r")
                .and_where(Expr::col(("r", "role")).eq(role))
                .take(),
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn invitation_scope_retains_actor_and_path_gates() {
            let actor = account_invite_actor().to_string(PostgresQueryBuilder);
            assert!(actor.contains("reader_identity"));
            assert!(actor.contains("request.path"));
            assert!(actor.contains("reader_lms_clients"));

            let company = invite_company().to_string(PostgresQueryBuilder);
            assert!(company.contains("reserve_class_participant_invitation"));
            assert!(company.contains("reserve_invitation_delivery_retry"));

            let academy = invite_academy().to_string(PostgresQueryBuilder);
            assert!(academy.contains("academy_actor"));
            assert!(academy.contains("mail.settings.manage"));
        }
    }
}
mod write {
    use crate::commands::{Commands, member, uid};
    use sea_query::{Expr, ExprTrait, Query, UnionType};
    use std::io::{self, Write};

    fn exists(relation: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", relation))
                .take(),
        )
    }

    // Keep path and permission checks bound to the same actor row.
    fn authorized(relation: &'static str, filter: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", relation), "a")
                .and_where(filter)
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let mut company_org = Query::select()
            .column("org")
            .from(("private", "account_invite_actor"))
            .and_where(Expr::col("manage"))
            .and_where(Expr::col("finance"))
            .take();
        let company_union = company_org
            .union(
                UnionType::All,
                Query::select()
                    .column("org")
                    .from(("private", "invite_company"))
                    .take(),
            )
            .union(
                UnionType::All,
                Query::select()
                    .column("org")
                    .from(("private", "invite_academy"))
                    .take(),
            )
            .take();
        c.install_built(
            "invite_lock_",
            exists("account_invite_actor").or(exists("invite_academy")),
            &[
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
                    Expr::col("user_id").eq(uid()),
                    "select,update(role)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    Expr::col("archived_at")
                        .is_null()
                        .and(Expr::col("id").in_subquery(company_union)),
                    "select,update(id)",
                ),
            ],
        )?;
        c.install_built(
            "invite_lock_",
            exists("invite_company"),
            &[
                (
                    "platform",
                    "enabled",
                    "private.platform_lms_settings",
                    Expr::col("singleton").and(Expr::col("enabled")),
                    "select,update(enabled)",
                ),
                (
                    "class",
                    "id",
                    "private.course_classes",
                    member("organisation_id", "invite_company", "org"),
                    "select,update(id)",
                ),
                (
                    "premium",
                    "organisation_id",
                    "private.company_premium_settings",
                    Expr::col("organisation_id")
                        .in_subquery(
                            Query::select()
                                .column("org")
                                .from(("private", "invite_company"))
                                .and_where(
                                    Expr::col("path").eq("/rpc/reserve_invitation_delivery_retry"),
                                )
                                .take(),
                        )
                        .and(Expr::col("enabled"))
                        .and(Expr::col("activation")),
                    "select,update(organisation_id)",
                ),
                (
                    "dispatch",
                    "invitation_id,organisation_id,status,class_id,delivery_class_bound",
                    "private.company_participant_invitation_dispatches",
                    Expr::tuple([Expr::col("invitation_id"), Expr::col("organisation_id")])
                        .in_subquery(
                            Query::select()
                                .columns(["source_id", "org"])
                                .from(("private", "invite_company"))
                                .and_where(
                                    Expr::col("path").eq("/rpc/reserve_invitation_delivery_retry"),
                                )
                                .take(),
                        ),
                    "select,update(status)",
                ),
            ],
        )?;
        c.install_built(
        "invite_",
        authorized("account_invite_actor",Expr::col(("a","manage")).and(Expr::col(("a","path")).is_in(["/rpc/reserve_account_creation","/rpc/reserve_participant_account_creation"]))),
        &[(
            "creation",
            "id,actor_id,request_id,email,display_name,requested_role,organisation_id,participant_organisation_id,participant_class_id,status,auth_user_id,created_at",
            "private.account_creation_requests",
            Expr::col("actor_id").eq(uid()),
            "select,insert(actor_id,request_id,email,display_name,requested_role,organisation_id,participant_organisation_id,participant_class_id),update(request_id)",
        )],
    )?;
        let company_reservation = authorized(
            "invite_company",
            Expr::col(("a", "path")).ne("/rpc/reserve_participant_account_creation"),
        );
        c.install_built(
        "invite_",
        company_reservation.clone(),
        &[(
            "dispatch",
            "id,actor_id,request_id,email,display_name,organisation_id,invitation_id,status,class_id,delivery_class_bound,created_at",
            "private.company_participant_invitation_dispatches",
            Expr::col("actor_id").eq(uid()),
            "select,insert(actor_id,request_id,email,display_name,organisation_id,invitation_id,status,class_id,delivery_class_bound)",
        )],
    )?;
        c.install_built(
            "invite_",
            authorized(
                "account_invite_actor",
                Expr::col(("a", "manage")).and(super::history::retry_access()),
            ),
            &[(
                "source",
                "id,email,display_name,requested_role,organisation_id,superseded_at",
                "public.invitation_requests",
                member("id", "account_invite_actor", "source_id")
                    .and(Expr::col("status").eq("failed"))
                    .and(Expr::col("delivery_rejected"))
                    .and(Expr::col("auth_user_id").is_null())
                    .and(Expr::col("requested_role").ne("owner")),
                "select,update(superseded_at)",
            )],
        )?;
        let actor_reservation =
            authorized("account_invite_actor", super::history::reservation_access());
        let reservation = Expr::col("actor_id")
            .eq(uid())
            .and(
                Expr::tuple([Expr::col("idempotency_key"), Expr::col("email")]).in_subquery(
                    Query::select()
                        .columns(["request_key", "address"])
                        .from(("private", "account_invite_actor"))
                        .take(),
                ),
            )
            .and(Expr::col("requested_role").ne("owner"))
            .and(
                Expr::col("requested_role")
                    .eq("participant")
                    .and(member("organisation_id", "invite_company", "org"))
                    .or(authorized(
                        "account_invite_actor",
                        Expr::col(("a", "manage")).and(
                            Expr::col(("invitation_requests", "organisation_id"))
                                .is_null()
                                .or(Expr::col(("a", "finance"))),
                        ),
                    )),
            );
        let audit = Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").is_in([
                "invitation.reserved",
                "company.participant_invitation_reserved",
            ]));
        c.install_built(
        "invite_",
        actor_reservation.or(company_reservation),
        &[
            (
                "reservation",
                "id,actor_id,idempotency_key,email,display_name,requested_role,organisation_id,retry_of",
                "public.invitation_requests",
                reservation,
                "select,insert(actor_id,idempotency_key,email,display_name,requested_role,organisation_id,retry_of)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ],
    )?;
        c.install_built(
        "invite_academy_",
        exists("invite_academy"),
        &[
            (
                "pin",
                "installation_id",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                "select,update(installation_id)",
            ),
            (
                "seat",
                "revision",
                "private.academy_seat_revision",
                Expr::col("singleton"),
                "select,update(revision)",
            ),
            (
                "course",
                "id,organisation_id",
                "public.course_runs",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("organisation_id").in_subquery(
                        Query::select()
                            .column("org")
                            .from(("private", "invite_academy"))
                            .and_where(Expr::col("source_id").is_not_null())
                            .take(),
                    )),
                "select,update(id)",
            ),
            (
                "requests",
                "id,actor_id,request_id,installation_id,email,display_name,role,organisation_id,mode,company_invitation,status,created_at,user_id,delivery_course_bound,delivery_course_id,retry_of,delivery_rejected",
                "private.academy_account_requests",
                Expr::tuple([Expr::col("actor_id"), Expr::col("request_id")]).in_subquery(
                    Query::select()
                        .columns(["id", "request_key"])
                        .from(("private", "invite_academy"))
                        .take(),
                )
                .or(member("id", "invite_academy", "source_id"))
                .or(member("retry_of", "invite_academy", "source_id")),
                "select,update(request_id),insert(actor_id,request_id,installation_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id,retry_of)",
            ),
        ],
    )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn invite_writes_preserve_request_pins_and_role_scope() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("invitation_writer"));
            commands(&mut c).unwrap();
            let sql = String::from_utf8(output).unwrap();
            for path in [
                "/rpc/reserve_account_creation",
                "/rpc/reserve_participant_account_creation",
                "/rpc/reserve_account_invitation",
                "/rpc/reserve_invitation_delivery_retry",
            ] {
                assert!(sql.contains(path));
            }
            assert!(sql.contains("company_participant_invitation_dispatches"));
            assert!(sql.contains("idempotency_key"));
            assert!(sql.contains("retry_of"));
            assert!(sql.contains("requested_role"));
            assert!(sql.contains("grant select,insert(actor_id,idempotency_key,email,display_name,requested_role,organisation_id,retry_of) on private.invite_reservation to authenticated;"));
            assert!(sql.contains("grant select,update(superseded_at)"));
        }
    }
}
fn invite_key() -> Expr {
    setting_uuid("luminovia.invite_key")
}

fn invite_source() -> Expr {
    setting_uuid("luminovia.invite_source")
}

fn invite_org() -> Expr {
    setting_uuid("luminovia.invite_org")
}

fn invite_address() -> Expr {
    setting("luminovia.invite_address")
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("account_invite_actor", scope::account_invite_actor()),
    built_view!("invite_company", scope::invite_company()),
    built_view!("invite_academy", scope::invite_academy()),
    built_view!("invite_retry_scope", history::invite_retry_scope()),
    built_view!("invite_address_taken", history::invite_address_taken()),
    built_view!(
        "invite_academy_activity",
        history::invite_academy_activity()
    ),
    built_view!("invite_previous", history::invite_previous()),
    built_view!("invite_recent", history::invite_recent()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
