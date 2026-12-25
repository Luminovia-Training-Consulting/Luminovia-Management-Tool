//! Row visibility only. These intermediate joins are private to the view
//! owner, including the organisation links used to disambiguate ownership.
use sea_query::{Expr, Query};

fn scalar_uid() -> Expr {
    Expr::from(Query::select().expr(crate::commands::uid()).take())
}

mod blocks {
    //! Company lecturer blocks and recursive blocked-job propagation.
    use super::scalar_uid;
    use crate::commands::uid;
    use crate::reader_scope::Source;
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType,
        WithClause,
    };

    fn exists(select: SelectStatement) -> Expr {
        Expr::exists(select)
    }

    pub(super) fn reader_company_blocks(_source: Source) -> SelectStatement {
        Query::select()
            .column("organisation_id")
            .from(("private", "company_lecturer_blocks"))
            .and_where(Expr::col("lecturer_id").eq(scalar_uid()))
            .and_where(Expr::col("blocked"))
            .take()
    }

    pub(super) fn reader_blocked_jobs(source: Source) -> SelectStatement {
        let mut anchor = Query::select()
            .column(("r", "job_id"))
            .from_as(("private", "client_course_requests"), "r")
            .join_as(
                JoinType::InnerJoin,
                source.table("reader_company_blocks"),
                "b",
                Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
            )
            .and_where(Expr::col(("r", "job_id")).is_not_null())
            .take();
        let recursive = Query::select()
            .column(("e", "job_id"))
            .from_as("blocked", "b")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("b", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "emergency_assignment_days"),
                "e",
                Expr::col(("e", "source_claim_id")).equals(("c", "id")),
            )
            .take();
        let cte = CommonTableExpression::new()
            .table_name("blocked")
            .columns(["id"])
            .query(anchor.union(UnionType::Distinct, recursive).take())
            .to_owned();
        let with = WithClause::new().recursive(true).cte(cte).to_owned();

        let offer_ids = Query::select()
            .column(("o", "job_id"))
            .from_as(("private", "job_commission_offers"), "o")
            .join_as(
                JoinType::InnerJoin,
                source.table("reader_company_blocks"),
                "b",
                Expr::col(("b", "organisation_id")).equals(("o", "organisation_id")),
            )
            .take();
        let run_ids = Query::select()
            .column(("j", "id"))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                source.table("reader_company_blocks"),
                "b",
                Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
            )
            .take();
        Query::select()
            .column("id")
            .from("blocked")
            .union(UnionType::All, offer_ids)
            .union(UnionType::All, run_ids)
            .with_cte(with)
            .take()
    }

    pub(super) fn reader_unblocked_jobs(source: Source) -> SelectStatement {
        let blocked = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(source.table("reader_blocked_jobs"), "b")
                .and_where(Expr::col(("b", "id")).equals(("j", "id")))
                .take(),
        );
        let confirmed = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "job_claims"), "c")
                .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("c", "status")).eq("confirmed"))
                .take(),
        );
        let company_lecturer = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_lecturers"), "t")
                .and_where(Expr::col(("t", "organisation_id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("t", "lecturer_id")).eq(uid()))
                .take(),
        );
        let invitee = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "job_publication_invitees"), "v")
                .and_where(Expr::col(("v", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("v", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("v", "cancelled_at")).is_null())
                .and_where(
                    Expr::from(Func::cust("statement_timestamp"))
                        .lt(Expr::col(("p", "selection_ends_at"))),
                )
                .take(),
        );
        let publication_hold = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "job_publication_plans"), "p")
                .and_where(Expr::col(("p", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("j", "status")).is_in(["published", "filled", "archived"]))
                .and_where(Expr::col(("p", "state")).is_in(["active", "expired"]))
                .and_where(
                    Expr::col(("p", "audience"))
                        .eq("selected")
                        .or(Expr::col(("p", "audience")).eq("priority").and(
                            Expr::from(Func::cust("statement_timestamp"))
                                .lt(Expr::col(("p", "selection_ends_at"))),
                        )),
                )
                .and_where(invitee.not())
                .take(),
        );
        let audience = Expr::col(("r", "id"))
            .is_null()
            .or(Expr::col(("j", "company_internal"))
                .or(Expr::col(("r", "own_lecturers_only")))
                .not())
            .or(source.teaching_role().and(company_lecturer));
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "course_run_id"),
                ("j", "status"),
                ("j", "urgent_reopened_at"),
            ])
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .and_where(blocked.not())
            .and_where(confirmed.or(audience.and(publication_hold.not())))
            .take()
    }
}
mod customer {
    use crate::commands::{selected_uuid, uid};
    use crate::reader_scope::{grant, teaching_role};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn exists(table: (&'static str, &'static str), alias: &'static str, condition: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(table, alias)
                .and_where(condition)
                .take(),
        )
    }
    fn col(table: &'static str, name: &'static str) -> Expr {
        Expr::col((table, name))
    }
    fn now() -> Expr {
        Func::cust("statement_timestamp").into()
    }
    fn membership(table: &'static str, schema: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), "x")
            .take()
    }
    pub(super) fn reader_customer_jobs() -> SelectStatement {
        let owned = membership("reader_job_owners", "private")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                col("m", "organisation_id").equals(("x", "organisation_id")),
            )
            .and_where(col("x", "job_id").equals(("j", "id")))
            .take();
        let released = membership("job_claims", "public")
            .and_where(col("x", "job_id").equals(("j", "id")))
            .and_where(col("x", "lecturer_id").eq(uid()))
            .and_where(col("x", "status").eq("confirmed"))
            .and_where(selected_uuid(col("x", "id"), "luminovia.released_claims"))
            .and_where(teaching_role())
            .and_where(super::release::not_blocked(col("j", "id")))
            .take();
        Query::select()
            .column(("j", "id"))
            .from_as(("public", "jobs"), "j")
            .and_where(
                grant("jobs.manage")
                    .or(exists(
                        ("private", "installation_identity"),
                        "i",
                        col("i", "edition").eq("internal"),
                    )
                    .and(Expr::exists(owned)))
                    .or(Expr::exists(released)),
            )
            .take()
    }
    pub(super) fn reader_customer_runs() -> SelectStatement {
        let managed = exists(
            ("private", "reader_grants"),
            "g",
            col("g", "permission").is_in(["jobs.manage", "courses.manage"]),
        );
        let dashboard = exists(
            ("private", "dashboard_memberships"),
            "m",
            col("m", "organisation_id").equals(("r", "organisation_id")),
        );
        let has_job = Expr::exists(
            membership("jobs", "public")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "reader_customer_jobs"),
                    "j",
                    col("j", "id").equals(("x", "id")),
                )
                .and_where(col("x", "course_run_id").equals(("r", "id")))
                .take(),
        );
        let instructor = col("i", "edition")
            .ne("internal")
            .and(teaching_role())
            .and(
                exists(
                    ("private", "reader_company_blocks"),
                    "b",
                    col("b", "organisation_id").equals(("r", "organisation_id")),
                )
                .not(),
            )
            .and(Expr::exists(
                membership("academy_course_instructors", "private")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "job_claims"),
                        "c",
                        col("c", "id").equals(("x", "claim_id")),
                    )
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "jobs"),
                        "j",
                        col("j", "id").equals(("c", "job_id")),
                    )
                    .and_where(col("x", "instructor_id").eq(uid()))
                    .and_where(col("x", "course_id").equals(("r", "id")))
                    .and_where(col("x", "released_at").is_null())
                    .and_where(col("j", "course_run_id").equals(("r", "id")))
                    .and_where(col("c", "lecturer_id").eq(uid()))
                    .and_where(col("c", "status").eq("confirmed"))
                    .take(),
            ));
        let enrolment = Expr::exists(
            membership("course_enrolments", "public")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "user_roles"),
                    "u",
                    col("u", "user_id")
                        .equals(("x", "user_id"))
                        .and(col("u", "role").eq("participant")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "company_participant_memberships"),
                    "m",
                    col("m", "user_id")
                        .equals(("x", "user_id"))
                        .and(col("m", "organisation_id").equals(("r", "organisation_id"))),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "organisations"),
                    "o",
                    col("o", "id")
                        .equals(("m", "organisation_id"))
                        .and(col("o", "archived_at").is_null()),
                )
                .and_where(col("x", "course_run_id").equals(("r", "id")))
                .and_where(col("x", "user_id").eq(uid()))
                .and_where(col("m", "status").eq("active"))
                .and_where(col("x", "status").is_in(["enrolled", "completed"]))
                .take(),
        );
        let premium = col("i", "edition")
            .eq("internal")
            .and(exists(
                ("private", "platform_lms_settings"),
                "s",
                col("s", "singleton").and(col("s", "enabled")),
            ))
            .and(exists(
                ("private", "company_premium_settings"),
                "s",
                col("s", "organisation_id")
                    .equals(("r", "organisation_id"))
                    .and(col("s", "enabled"))
                    .and(col("s", "activation")),
            ));
        let commit = col("x", "terms").binary(PgBinOper::CastJsonField, "release_commit");
        let modules = col("x", "terms")
            .binary(PgBinOper::GetJsonField, "modules")
            .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
        let licence = col("i", "edition").ne("internal").and(Expr::exists(
            membership("installation_verified_licence", "private")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "academy_course_access"),
                    "a",
                    col("a", "installation_id").equals(("x", "installation_id")),
                )
                .and_where(col("x", "installation_id").equals(("i", "installation_id")))
                .and_where(col("x", "starts_at").lte(now()))
                .and_where(now().lt(col("x", "grace_until")))
                .and_where(commit.eq(col("a", "release_commit")))
                .and_where(Expr::from(Func::coalesce([modules, Expr::val(false)])))
                .take(),
        ));
        Query::select()
            .column(("r", "id"))
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::CrossJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .and_where(
                managed
                    .or(dashboard)
                    .or(has_job)
                    .or(instructor)
                    .or(enrolment.and(premium.or(licence))),
            )
            .take()
    }
}
mod links {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    pub(super) fn reader_job_links() -> SelectStatement {
        let mut request = Query::select()
            .columns(["job_id", "organisation_id"])
            .from(("private", "client_course_requests"))
            .and_where(Expr::col("job_id").is_not_null())
            .and_where(Expr::col("organisation_id").is_not_null())
            .take();
        let offer = Query::select()
            .columns(["job_id", "organisation_id"])
            .from(("private", "job_commission_offers"))
            .and_where(Expr::col("organisation_id").is_not_null())
            .take();
        let courses = Query::select()
            .expr(Expr::col(("j", "id")))
            .expr(Expr::col(("r", "organisation_id")))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .and_where(Expr::col(("r", "organisation_id")).is_not_null())
            .take();
        request
            .union(UnionType::Distinct, offer)
            .union(UnionType::Distinct, courses)
            .take()
    }
    pub(super) fn reader_job_owners() -> SelectStatement {
        let other = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_job_links"), "other")
            .and_where(Expr::col(("other", "job_id")).equals(("l", "job_id")))
            .and_where(
                Expr::col(("other", "organisation_id")).ne(Expr::col(("l", "organisation_id"))),
            )
            .take();
        Query::select()
            .columns([("l", "job_id"), ("l", "organisation_id")])
            .from_as(("private", "reader_job_links"), "l")
            .and_where(Expr::exists(other).not())
            .take()
    }
}
mod release {
    use super::scalar_uid;
    use crate::reader_scope::teaching_role;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn not_blocked(job_id: Expr) -> Expr {
        let no_company_blocks = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_company_blocks"))
                .take(),
        )
        .not();
        let job_not_blocked = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_blocked_jobs"), "b")
                .and_where(Expr::col(("b", "id")).eq(job_id))
                .take(),
        )
        .not();
        no_company_blocks.or(job_not_blocked)
    }

    pub(super) fn reader_release_inputs_v2() -> SelectStatement {
        let org_override = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "organisation_assignment_customer_policies"))
                .and_where(Expr::col("mode").ne("inherit"))
                .take(),
        );
        let policy_active = Expr::col(("d", "mode"))
            .is_in(["on_confirmation", "scheduled"])
            .or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "organisation_assignment_customer_policies"))
                    .and_where(Expr::col("mode").is_in(["on_confirmation", "scheduled"]))
                    .take(),
            ));
        let effective_mode: Expr = Expr::case(
            Expr::col(("p", "mode"))
                .is_not_null()
                .and(Expr::col(("p", "mode")).ne("inherit")),
            Expr::col(("p", "mode")),
        )
        .finally(Expr::col(("d", "mode")))
        .into();
        Query::select()
            .columns([("c", "id"), ("c", "job_id")])
            .expr_as(Expr::col(("d", "mode")), "default_mode")
            .expr_as(Expr::col(("d", "lead_hours")), "default_hours")
            .columns([("p", "mode"), ("p", "lead_hours")])
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::CrossJoin,
                ("private", "assignment_customer_policy"),
                "d",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "reader_job_owners"),
                "o",
                Expr::col(("o", "job_id"))
                    .equals(("c", "job_id"))
                    .and(org_override),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "organisation_assignment_customer_policies"),
                "p",
                Expr::col(("p", "organisation_id")).equals(("o", "organisation_id")),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("c", "lecturer_id")).eq(scalar_uid()))
            .and_where(teaching_role())
            .and_where(policy_active)
            .and_where(effective_mode.is_in(["on_confirmation", "scheduled"]))
            .and_where(not_blocked(Expr::col(("c", "job_id"))))
            .take()
    }

    pub(super) fn reader_release_session_times() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("c", "id")), "claim_id")
            .column(("s", "starts_at"))
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "claim_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("s", "released_at")).is_null()),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("c", "lecturer_id")).eq(scalar_uid()))
            .and_where(teaching_role())
            .and_where(not_blocked(Expr::col(("c", "job_id"))))
            .take()
    }
}
mod visibility {
    //! Lecturer job visibility and the combined jobs.manage/teacher projection.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    use crate::commands::uid;
    use crate::reader_scope::{grant, teaching_role};

    pub(super) fn reader_teacher_jobs() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "course_run_id"),
                ("j", "status"),
                ("j", "urgent_reopened_at"),
            ])
            .from_as(("private", "reader_unblocked_jobs"), "j")
            .and_where(teaching_role())
            .take()
    }
    pub(super) fn reader_visible_jobs() -> SelectStatement {
        let mut manager = Query::select()
            .column(("j", "id"))
            .from_as(("public", "jobs"), "j")
            .and_where(grant("jobs.manage"))
            .take();
        let emergency = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "emergency_assignment_days"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("e", "source_claim_id")),
            )
            .and_where(Expr::col(("e", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .take();
        let confirmed = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "a")
            .and_where(Expr::col(("a", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("a", "status")).eq("confirmed"))
            .take();
        let own_claim = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(
                Expr::col(("c", "status"))
                    .eq("confirmed")
                    .or(Expr::exists(confirmed).not()),
            )
            .take();
        let teacher = Query::select()
            .column(("j", "id"))
            .from_as(("private", "reader_teacher_jobs"), "j")
            .and_where(grant("jobs.manage").not())
            .and_where(
                Expr::col(("j", "urgent_reopened_at"))
                    .is_null()
                    .or(Expr::exists(emergency).not()),
            )
            .and_where(
                Expr::col(("j", "status"))
                    .eq("published")
                    .or(Expr::exists(own_claim)),
            )
            .take();
        manager.union(UnionType::All, teacher).take()
    }
}
room_registry!(PROJECTIONS, {
    "reader_company_blocks" => blocks::reader_company_blocks,
    "reader_blocked_jobs" => blocks::reader_blocked_jobs,
    "reader_unblocked_jobs" => blocks::reader_unblocked_jobs,
},
    built_view!("reader_teacher_jobs", visibility::reader_teacher_jobs()),
    built_view!("reader_visible_jobs", visibility::reader_visible_jobs()),
    built_view!("reader_job_links", links::reader_job_links()),
    built_view!("reader_job_owners", links::reader_job_owners()),
    built_view!(
        "reader_release_inputs_v2",
        release::reader_release_inputs_v2()
    ),
    built_view!(
        "reader_release_session_times",
        release::reader_release_session_times()
    ),
    built_view!("reader_customer_jobs", customer::reader_customer_jobs()),
    built_view!("reader_customer_runs", customer::reader_customer_runs()),
);

#[cfg(test)]
mod tests {
    use super::{blocks, customer, links, release};
    use crate::reader_scope::Source;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn audience_graph_keeps_distinct_recursive_edges() {
        let blocked = blocks::reader_blocked_jobs(Source::Private).to_string(PostgresQueryBuilder);
        assert!(blocked.starts_with("WITH RECURSIVE"));
        assert_eq!(blocked.matches(" UNION ALL ").count(), 2);
        assert_eq!(blocked.matches(" UNION ").count(), 3);
        let owners = links::reader_job_owners().to_string(PostgresQueryBuilder);
        assert!(owners.contains("NOT EXISTS"));
    }

    #[test]
    fn audience_release_keeps_claim_and_licence_checks() {
        let release = release::reader_release_inputs_v2().to_string(PostgresQueryBuilder);
        assert!(release.contains("SELECT auth.uid()"));
        assert!(release.contains("reader_company_blocks"));
        assert!(release.contains("reader_blocked_jobs"));
        assert!(release.contains("organisation_assignment_customer_policies"));
        assert!(release.contains("on_confirmation"));
        assert!(release.contains("scheduled"));
        assert!(release.contains("inherit"));
        assert!(!release.contains("reader_teacher_jobs"));
        let times = release::reader_release_session_times().to_string(PostgresQueryBuilder);
        assert!(times.contains("SELECT auth.uid()"));
        assert!(times.contains("reader_company_blocks"));
        assert!(times.contains("reader_blocked_jobs"));
        assert!(!times.contains("reader_teacher_jobs"));
        let jobs = customer::reader_customer_jobs().to_string(PostgresQueryBuilder);
        assert!(jobs.contains("luminovia.released_claims"));
        assert!(jobs.contains("reader_company_blocks"));
        assert!(jobs.contains("reader_blocked_jobs"));
        assert!(!jobs.contains("reader_teacher_jobs"));
        let runs = customer::reader_customer_runs().to_string(PostgresQueryBuilder);
        assert!(runs.contains("release_commit"));
        assert!(runs.contains("grace_until"));
        assert!(runs.contains("company_premium_settings"));
    }
}
