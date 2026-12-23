//! Access-filtered course and daily assignment facts. No caller-supplied SQL.
use super::Projection;
#[cfg(test)]
use super::commands::Commands;
mod actor {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn start_actor() -> SelectStatement {
        let grant = |permission: &'static str| {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "reader_grants"))
                    .and_where(Expr::col("permission").eq(permission))
                    .take(),
            )
        };
        let lecturer = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
                .take(),
        );
        let client = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq("client"))
                .take(),
        );
        Query::select()
            .columns([("p", "id"), ("p", "display_name"), ("p", "time_zone")])
            .expr_as(grant("courses.manage"), "manager")
            .expr_as(lecturer, "lecturer")
            .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
            .expr_as(
                Expr::from(
                    Func::cust("NULLIF")
                        .arg(
                            Func::cust("pg_catalog.current_setting")
                                .arg("luminovia.start_run")
                                .arg(true),
                        )
                        .arg(""),
                )
                .cast_as("uuid"),
                "target",
            )
            .expr_as(client, "client")
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_identity"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("a", "operational"))),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .take()
    }

    pub(super) fn start_allowed() -> SelectStatement {
        let claim = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "jobs"), "j")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "job_id")).equals(("j", "id")),
                )
                .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                .and_where(Expr::col(("c", "status")).eq("confirmed"))
                .take(),
        );
        let company_member = Expr::col(("a", "client"))
            .and(Expr::col(("r", "archived_at")).is_null())
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "dashboard_memberships"), "m")
                    .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                    .take(),
            ));
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("r", "archived_at"),
                ("r", "time_zone"),
                ("r", "delivery_type"),
                ("r", "venue"),
                ("r", "template_id"),
                ("r", "published"),
            ])
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::CrossJoin,
                ("private", "start_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "internal")))
            .and_where(
                Expr::col(("a", "manager"))
                    .or(Expr::col(("a", "lecturer")).and(claim))
                    .or(company_member),
            )
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn readiness_actor_queries_match_the_legacy_projection_shapes() {
            let actor = start_actor().to_string(PostgresQueryBuilder);
            assert!(actor.contains(r#""private"."reader_grants""#));
            assert!(actor.contains(r#""private"."reader_roles""#));
            assert!(actor.contains("courses.manage"));
            assert!(actor.contains("senior_lecturer"));
            assert!(actor.contains("luminovia.start_run"));
            let allowed = start_allowed().to_string(PostgresQueryBuilder);
            assert!(allowed.contains(r#""private"."start_actor""#));
            assert!(allowed.contains(r#""public"."job_claims""#));
            assert!(allowed.contains("confirmed"));
            assert!(allowed.contains("internal"));
        }
    }
}
mod allocations {
    //! Assignment allocations scoped to readiness management and the current lecturer.
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn role(predicate: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(predicate)
                .take(),
        )
    }

    pub(super) fn start_allocations() -> SelectStatement {
        let allowed = Query::select()
            .column("id")
            .from(("private", "start_allowed"))
            .take();
        let request = Expr::from(
            Func::cust("pg_catalog.current_setting")
                .arg("request.path")
                .arg(true),
        );
        let own_preparation = Expr::col(("r", "id"))
            .equals(("a", "target"))
            .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
            .and(request.is_in([
                "/rpc/mark_course_day_prepared",
                "/rpc/set_course_access_prepared",
            ]));
        let teacher = role(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]));
        let admin = role(Expr::col(("u", "role")).eq("admin"))
            .and(crate::training_dao::permission("jobs.manage"));

        Query::select()
            .expr_as(Expr::col(("j", "course_run_id")), "run_id")
            .columns([
                ("c", "lecturer_id"),
                ("s", "id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("r", "time_zone"),
            ])
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "claim_id")).equals(("c", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("c", "lecturer_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "start_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "internal")))
            .and_where(
                Expr::col(("r", "id"))
                    .in_subquery(allowed)
                    .or(own_preparation),
            )
            .and_where(Expr::col(("j", "status")).ne("archived"))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("s", "released_at")).is_null())
            .and_where(teacher.or(admin))
            .take()
    }
}
mod contacts {
    //! Readiness contact projection, expressed as a typed SeaQuery statement.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn start_contacts() -> SelectStatement {
        let indexed = Query::select()
            .column("id")
            .from(("private", "start_run_index_v2"))
            .take();
        let teaching = Query::select()
            .column("course_run_id")
            .from(("private", "start_teaching"))
            .and_where(Expr::col("customer"))
            .take();
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .columns([("c", "id"), ("c", "name"), ("c", "email"), ("c", "phone")])
            .expr_as(Expr::col(("w", "contact_id")), "own_id")
            .expr_as(Expr::col(("d", "organisation_id")), "configured")
            .expr_as(Expr::col(("d", "contact_id")), "default_id")
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisation_contacts"),
                "c",
                Expr::col(("c", "organisation_id"))
                    .equals(("o", "id"))
                    .and(Expr::col(("c", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_workspace_settings"),
                "w",
                Expr::col(("w", "run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "company_dispatch_settings"),
                "d",
                Expr::col(("d", "organisation_id")).equals(("o", "id")),
            )
            .and_where(
                Expr::col(("r", "id"))
                    .in_subquery(indexed)
                    .or(Expr::col(("r", "id")).in_subquery(teaching)),
            )
            .take()
    }
}
#[path = "readiness_dao.rs"]
mod dao;
mod delivery {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn start_delivery() -> SelectStatement {
        let indexed = Query::select()
            .column("id")
            .from(("private", "start_run_index_v2"))
            .take();
        let allocation = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "start_allocations"), "x")
            .and_where(Expr::col(("x", "run_id")).equals(("r", "id")))
            .and_where(Expr::col(("x", "lecturer_id")).eq(Func::cust("auth.uid")))
            .take();
        Query::select()
            .expr_as(Expr::col(("r", "id")), "run_id")
            .columns([
                ("r", "time_zone"),
                ("r", "delivery_type"),
                ("r", "venue"),
                ("s", "meeting_url"),
                ("l", "url"),
                ("l", "company_platform"),
                ("d", "defaults"),
                ("d", "overrides_enabled"),
            ])
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_readiness_settings"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_meeting_links"),
                "l",
                Expr::col(("l", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(
                Expr::col(("r", "id")).in_subquery(indexed).or(Expr::from(
                    Func::cust("pg_catalog.current_setting")
                        .arg("request.path")
                        .arg(true),
                )
                .eq("/rpc/set_course_access_prepared")
                .and(Expr::exists(allocation))),
            )
            .take()
    }
}
#[path = "readiness_files.rs"]
mod files;
mod index {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn start_run_index_v2() -> SelectStatement {
        let visible_job = Query::select()
            .expr_as(Expr::val(1), "visible")
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("r", "published")).not())
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
            .limit(1)
            .take();
        let publication = Expr::col(("publication", "visible")).is_not_null();
        let allowed = Expr::col(("own", "id"))
            .is_not_null()
            .or(Expr::col(("a", "target"))
                .equals(("r", "id"))
                .and(
                    Func::cust("pg_catalog.current_setting")
                        .args([Expr::val("request.path"), Expr::val(true)])
                        .eq("/rpc/course_readiness"),
                )
                .and(Expr::col(("vis", "id")).is_not_null())
                .and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_lms_clients"), "x")
                        .and_where(
                            Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                ))
                .and(Expr::col(("r", "published")).or(publication.clone())));
        let company_member = Expr::col(("a", "client"))
            .and(Expr::col(("r", "archived_at")).is_null())
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "dashboard_memberships"), "m")
                    .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                    .take(),
            ));
        let company_manager = company_member.and(Expr::col(("a", "manager")).not());
        let organisation_name = Expr::case(
            Expr::col(("vis", "id")).is_not_null(),
            Expr::col(("o", "name")),
        );
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("r", "time_zone"),
                ("r", "delivery_type"),
                ("t", "title"),
            ])
            .expr_as(organisation_name, "organisation_name")
            .expr_as(Expr::col(("vis", "id")).is_not_null(), "customer")
            .expr_as(Expr::col(("own", "id")).is_null(), "company_only")
            .expr_as(Expr::col(("r", "published")).or(publication), "offered")
            .column(("s", "preparation_deadline"))
            .expr_as(company_manager, "company_manager")
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::CrossJoin,
                ("private", "start_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "start_allowed"),
                "own",
                Expr::col(("own", "id")).equals(("r", "id")),
            )
            .join_lateral(
                JoinType::LeftJoin,
                visible_job,
                "publication",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "reader_customer_runs"),
                "vis",
                Expr::col(("vis", "id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("r", "organisation_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_readiness_settings"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(Expr::col(("a", "internal")))
            .and_where(allowed)
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn readiness_index_keeps_visibility_and_publication_conditions() {
            let sql = start_run_index_v2().to_string(PostgresQueryBuilder);
            for fragment in [
                "reader_customer_runs",
                "reader_lms_clients",
                "course_readiness_settings",
                "start_allowed",
                "course_templates",
                "archived_at",
                "course_readiness",
                "published",
                "filled",
            ] {
                assert!(sql.contains(fragment), "missing {fragment}: {sql}");
            }
            assert!(sql.contains("LEFT JOIN LATERAL"));
        }
    }
}
mod meeting {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn setting(name: &str) -> Expr {
        Func::cust("pg_catalog.current_setting")
            .arg(name)
            .arg(true)
            .into()
    }
    fn exists(q: SelectStatement) -> Expr {
        Expr::exists(q)
    }
    fn confirmed_run() -> SelectStatement {
        Query::select()
            .column(("j", "id"))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take()
    }
    pub(super) fn start_meeting_target() -> SelectStatement {
        let lms = Query::select()
            .column("organisation_id")
            .from(("private", "reader_lms_clients"))
            .take();
        let instructors = Query::select()
            .column(("x", "course_id"))
            .from_as(("private", "academy_course_instructors"), "x")
            .and_where(Expr::col(("x", "course_id")).equals(("r", "id")))
            .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("x", "instructor_id")).equals(("a", "id")))
            .and_where(Expr::col(("x", "released_at")).is_null())
            .take();
        let mut lecturers = confirmed_run();
        lecturers.and_where(Expr::col(("a", "internal")).or(exists(instructors)));
        let blocked = Query::select()
            .column(("b", "organisation_id"))
            .from_as(("private", "reader_company_blocks"), "b")
            .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
            .take();
        let premium = Query::select()
            .column(("s", "organisation_id"))
            .from_as(("private", "company_premium_settings"), "s")
            .and_where(Expr::col(("s", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("s", "enabled")).eq(true))
            .and_where(Expr::col(("s", "activation")).eq(true))
            .take();
        Query::select()
            .columns([("r", "id"), ("r", "organisation_id"), ("a", "internal")])
            .from_as(("public", "course_runs"), "r")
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
                ("private", "start_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(Expr::col(("r", "delivery_type")).eq("online"))
            .and_where(Expr::col(("r", "id")).equals(("a", "target")))
            .and_where(
                Expr::col(("r", "id")).in_subquery(
                    Query::select()
                        .column("id")
                        .from(("private", "reader_customer_runs"))
                        .take(),
                ),
            )
            .and_where(
                Expr::col(("a", "manager"))
                    .eq(true)
                    .or(Expr::col(("r", "organisation_id")).in_subquery(lms))
                    .or(Expr::col(("a", "lecturer"))
                        .eq(true)
                        .and(exists(blocked).not())
                        .and(exists(lecturers))),
            )
            .and_where(
                (Expr::col(("a", "internal"))
                    .eq(true)
                    .and(Expr::col(("i", "enabled")).eq(true))
                    .and(exists(premium)))
                .or(Expr::col(("a", "internal"))
                    .eq(false)
                    .and(
                        Expr::col(("i", "starts_at"))
                            .lte(Expr::from(Func::cust("pg_catalog.statement_timestamp"))),
                    )
                    .and(
                        Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                            .lt(Expr::col(("i", "expires_at"))),
                    )
                    .and(Expr::col(("i", "installed_release")).equals(("i", "licensed_release")))
                    .and(Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")))),
            )
            .and_where(setting("request.path").is_in([
                "/rpc/set_course_meeting_link",
                "/rpc/set_course_company_platform",
            ]))
            .take()
    }
    pub(super) fn start_meeting_times() -> SelectStatement {
        Query::select()
            .columns([("s", "course_run_id"), ("s", "ends_at")])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "start_meeting_target"),
                "t",
                Expr::col(("t", "id")).equals(("s", "course_run_id")),
            )
            .take()
    }
    pub(super) fn start_meeting_scope() -> SelectStatement {
        let sessions = || {
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "course_sessions"), "s")
                .and_where(Expr::col(("s", "course_run_id")).equals(("t", "id")))
                .take()
        };
        let observed = || Expr::col(("pin", "observed"));
        let ends = || Expr::col(("s", "ends_at"));
        let ended = sessions()
            .and_where(ends().cast_as("text").eq(observed()))
            .take();
        let instant = Expr::from(
            Func::cust("NULLIF")
                .arg(Func::cust("NULLIF").arg(observed()).arg(""))
                .arg("unscheduled"),
        )
        .cast_as("timestamptz");
        let later = sessions().and_where(ends().gt(instant)).take();
        let matches = Expr::case(observed().eq("unscheduled"), exists(sessions()).not())
            .finally(exists(ended).and(exists(later).not()));
        let pin = Query::select()
            .expr_as(setting("luminovia.meeting_last_end"), "observed")
            .take();
        Query::select()
            .columns([("t", "id"), ("t", "organisation_id"), ("t", "internal")])
            .from_as(("private", "start_meeting_target"), "t")
            .join_lateral(JoinType::InnerJoin, pin, "pin", Expr::val(true))
            .and_where(matches.into())
            .take()
    }
}
mod people {
    //! Participant and teaching projections for readiness.
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn start_people() -> SelectStatement {
        let allocations = Query::select()
            .columns(["run_id", "lecturer_id"])
            .from(("private", "training_allocations"))
            .distinct()
            .take();
        Query::select()
            .columns([("x", "run_id"), ("p", "id"), ("p", "display_name")])
            .expr_as(Expr::col(("h", "id")).is_not_null(), "acknowledged")
            .expr_as(Expr::col(("m", "lecturer_id")).is_not_null(), "has_file")
            .expr_as(
                Expr::case(
                    Expr::col(("p", "id"))
                        .eq(Func::cust("auth.uid"))
                        .or(Expr::col(("a", "manager"))),
                    Expr::col(("o", "revision")),
                ),
                "revision",
            )
            .expr_as(
                Expr::case(
                    Expr::col(("p", "id"))
                        .eq(Func::cust("auth.uid"))
                        .or(Expr::col(("a", "manager"))),
                    Expr::col(("v", "id")),
                ),
                "file_id",
            )
            .expr_as(
                Expr::case(
                    Expr::col(("p", "id"))
                        .eq(Func::cust("auth.uid"))
                        .or(Expr::col(("a", "manager"))),
                    Expr::col(("v", "original_name")),
                ),
                "file_name",
            )
            .from_subquery(allocations, "x")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("x", "lecturer_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "start_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_readiness_settings"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("x", "run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_instruction_receipts"),
                "h",
                Expr::col(("h", "course_run_id"))
                    .equals(("x", "run_id"))
                    .and(Expr::col(("h", "user_id")).equals(("p", "id")))
                    .and(Expr::col(("h", "instruction_version")).eq(Func::coalesce([
                        Expr::col(("s", "instruction_version")),
                        Expr::val(1),
                    ]))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_teaching_outlines"),
                "o",
                Expr::col(("o", "course_run_id"))
                    .equals(("x", "run_id"))
                    .and(Expr::col(("o", "lecturer_id")).equals(("p", "id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_outlines"),
                "m",
                Expr::col(("m", "run_id"))
                    .equals(("x", "run_id"))
                    .and(Expr::col(("m", "lecturer_id")).equals(("p", "id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("o", "version_id"))
                    .and(Expr::col(("m", "lecturer_id")).is_not_null()),
            )
            .take()
    }

    pub(super) fn start_teaching() -> SelectStatement {
        Query::select()
            .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
            .expr_as(Expr::col(("c", "id")), "claim_id")
            .expr_as(Expr::col(("j", "id")), "job_id")
            .columns([("j", "title"), ("j", "time_zone"), ("j", "delivery_type")])
            .expr_as(Expr::col(("r", "id")), "course_run_id")
            .expr_as(
                Expr::case(
                    Expr::col(("vis", "id")).is_not_null(),
                    Expr::col(("j", "customer_name")),
                )
                .finally(Expr::val("")),
                "customer_name",
            )
            .expr_as(
                Expr::case(
                    Expr::col(("vis", "id")).is_not_null(),
                    Expr::col(("j", "location")),
                )
                .finally(Expr::val("")),
                "location",
            )
            .expr_as(Expr::col(("vis", "id")).is_not_null(), "customer")
            .columns([
                ("p", "materials_ready"),
                ("p", "location_ready"),
                ("p", "contact_ready"),
                ("p", "version"),
            ])
            .expr_as(
                Expr::from(Func::coalesce([
                    Expr::col(("l", "enabled")),
                    Expr::val(false),
                ]))
                .and(Expr::col(("o", "id")).is_not_null()),
                "materials",
            )
            .expr_as(
                Func::coalesce([
                    Expr::col(("b", "activation")).and(Expr::col(("b", "enabled"))),
                    Expr::val(false),
                ]),
                "premium",
            )
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("s", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_visible_jobs"),
                "access",
                Expr::col(("access", "id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "start_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "reader_customer_jobs"),
                "vis",
                Expr::col(("vis", "id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("j", "course_run_id"))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "platform_lms_settings"),
                "l",
                Expr::col(("l", "singleton")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "company_premium_settings"),
                "b",
                Expr::col(("b", "organisation_id")).equals(("o", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "teaching_preparation"),
                "p",
                Expr::col(("p", "claim_id")).equals(("c", "id")),
            )
            .and_where(Expr::col(("a", "internal")))
            .and_where(Expr::col(("a", "lecturer")))
            .and_where(Expr::col(("s", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("s", "released_at")).is_null())
            .take()
    }
}
mod policies {
    //! Scope responsibility names and manager-only IDs independently.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn eligible_person(alias: &'static str, column: &'static str) -> Expr {
        let course_manager = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "x",
                Expr::col(("x", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals((alias, "id")))
            .and_where(Expr::col(("x", "permission")).eq("courses.manage"))
            .take();
        Expr::col((alias, "id"))
            .equals(("s", column))
            .and(Expr::col((alias, "active")))
            .and(Expr::exists(course_manager))
    }

    pub(super) fn start_policies() -> SelectStatement {
        Query::select()
            .column(("s", "course_run_id"))
            .expr_as(Expr::col(("person", "display_name")), "responsible")
            .expr_as(Expr::col(("backup", "display_name")), "backup")
            .column(("s", "version"))
            .expr_as(
                Expr::case(Expr::col(("a", "manager")), Expr::col(("person", "id"))),
                "responsible_id",
            )
            .expr_as(
                Expr::case(Expr::col(("a", "manager")), Expr::col(("backup", "id"))),
                "backup_id",
            )
            .from_as(("private", "course_start_policies"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "start_allowed"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "start_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "profiles"),
                "person",
                eligible_person("person", "responsible_user_id"),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "profiles"),
                "backup",
                eligible_person("backup", "backup_user_id"),
            )
            .take()
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("start_actor", actor::start_actor()),
    built_view!("start_allowed", actor::start_allowed()),
    built_view!("start_run_index_v2", index::start_run_index_v2()),
    built_view!("start_run_times", dao::start_run_times()),
    built_view!("start_staff", dao::start_staff()),
    built_view!("start_policies", policies::start_policies()),
    built_view!("start_allocations", allocations::start_allocations()),
    built_view!("start_delivery", delivery::start_delivery()),
    built_view!(
        "start_delivery_slots",
        crate::training_dao::Scope::Readiness.start_delivery_slots()
    ),
    built_view!("start_settings", dao::start_settings()),
    built_view!("start_tasks", dao::start_tasks()),
    built_view!("start_people", people::start_people()),
    built_view!("start_jobs", dao::start_jobs()),
    built_view!("start_teaching", people::start_teaching()),
    built_view!("start_contacts", contacts::start_contacts()),
    built_view!("start_preparation", dao::start_preparation()),
    built_view!("start_meeting_target", meeting::start_meeting_target()),
    built_view!("start_meeting_times", meeting::start_meeting_times()),
    built_view!("start_meeting_scope", meeting::start_meeting_scope()),
    built_view!("start_job_files", files::start_job_files()),
    built_view!("start_materials", files::start_materials()),
];

#[path = "readiness_write/mod.rs"]
mod write;
pub(super) use write::commands;

#[test]
fn confirmation_timestamps_are_writable_only_in_writer_installations() {
    for login in [None, Some("fixture_writer")] {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, login)).unwrap();
        let generated = String::from_utf8(output).unwrap();
        for (relation, field) in [
            ("start_confirm_days", "prepared_at"),
            ("start_confirm_access", "confirmed_at"),
        ] {
            let suffix = format!(" on private.{relation} to authenticated;");
            let grant = generated
                .lines()
                .find(|line| line.trim_start().starts_with("grant ") && line.ends_with(&suffix));
            assert_eq!(grant.is_some(), login.is_some(), "{relation}");
            if let Some(grant) = grant {
                for verb in ["insert(", "update("] {
                    let columns = grant.split_once(verb).unwrap().1.split_once(')').unwrap().0;
                    assert!(columns.split(',').any(|name| name == field), "{grant}");
                }
            }
        }
    }
}

#[test]
fn readiness_and_training_only_install_built_projections() {
    for projection in PROJECTIONS.iter().chain(super::training::PROJECTIONS) {
        // Render during the test too, including the optional edition branches.
        assert!(!projection.rows().is_empty());
    }
}

#[test]
fn readiness_reversible_grants_and_task_projection_match_contract() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("fixture_writer"))).unwrap();
    let generated = String::from_utf8(output).unwrap();
    let done_grant = generated
        .lines()
        .find(|line| {
            line.trim_start().starts_with("grant ")
                && line.ends_with(" on private.start_done_tasks to authenticated;")
        })
        .unwrap();
    assert!(done_grant.contains("archived_at"), "{done_grant}");
    let days_grant = generated
        .lines()
        .find(|line| {
            line.trim_start().starts_with("grant ")
                && line.ends_with(" on private.start_confirm_days to authenticated;")
        })
        .unwrap();
    assert!(
        days_grant.contains(",delete on private.start_confirm_days"),
        "{days_grant}"
    );
    let ack_grant = generated
        .lines()
        .find(|line| {
            line.trim_start().starts_with("grant ")
                && line.ends_with(" on private.start_ack_receipts to authenticated;")
        })
        .unwrap();
    assert!(
        ack_grant.contains(",delete on private.start_ack_receipts"),
        "{ack_grant}"
    );
    assert!(generated.contains("course.preparation.day_reopened"));
    assert!(generated.contains("course.preparation.instructions_reopened"));
    assert!(generated.contains("instructions_reopened"));
    let tasks_sql = dao::start_tasks().to_string(sea_query::PostgresQueryBuilder);
    assert!(tasks_sql.contains("archived_at"), "{tasks_sql}");
    assert!(!tasks_sql.contains("archived_at\" IS NULL"), "{tasks_sql}");
}
