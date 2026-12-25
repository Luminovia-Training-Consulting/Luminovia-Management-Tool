//! Run, registration and publication scope. A participant may withdraw only
//! their own enrolment. Changing its state must not invalidate chat cleanup.
use super::{Projection, commands::Commands};
mod read {
    //! Typed enrolment run, roster, publication, and event projections.
    use crate::{commands::uid, reader_scope::grant};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    fn enrol_actor_teacher() -> Expr {
        let claims = one("public", "jobs", "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::exists(
                one("private", "reader_roles", "rr")
                    .and_where(Expr::col(("rr", "role")).is_in(["lecturer", "senior_lecturer"]))
                    .take(),
            ))
            .and_where(
                Expr::exists(
                    one("private", "reader_company_blocks", "b")
                        .and_where(
                            Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                )
                .not(),
            )
            .and_where(
                Expr::col(("a", "edition")).eq("internal").or(Expr::exists(
                    one("private", "academy_course_instructors", "x")
                        .and_where(Expr::col(("x", "course_id")).equals(("r", "id")))
                        .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
                        .and_where(Expr::col(("x", "instructor_id")).eq(uid()))
                        .and_where(Expr::col(("x", "released_at")).is_null())
                        .take(),
                )),
            )
            .take();
        Expr::exists(claims)
    }

    pub(super) fn enrol_context() -> SelectStatement {
        let participant = Expr::exists(
            one("public", "user_roles", "u")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "company_participant_memberships"),
                    "m",
                    Expr::col(("m", "user_id")).equals(("u", "user_id")),
                )
                .and_where(Expr::col(("u", "user_id")).eq(uid()))
                .and_where(Expr::col(("u", "role")).eq("participant"))
                .and_where(Expr::col(("m", "status")).eq("active"))
                .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        );
        let confirmed = Expr::exists(
            one("auth", "users", "u")
                .and_where(Expr::col(("u", "id")).eq(uid()))
                .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
                .take(),
        );
        let premium = Expr::col(("a", "premium")).and(
            Expr::col(("a", "edition")).ne("internal").or(Expr::exists(
                one("private", "company_premium_settings", "p")
                    .and_where(Expr::col(("p", "organisation_id")).equals(("r", "organisation_id")))
                    .and_where(Expr::col(("p", "enabled")))
                    .and_where(Expr::col(("p", "activation")))
                    .take(),
            )),
        );
        let jobs = grant("jobs.manage");
        // Managers can review planning history independently of the LMS. Keep
        // the exception inside the active-organisation guard and on this RPC only.
        let timeline = crate::commands::path().eq("/rpc/course_timeline");
        let client = Expr::exists(
            one("private", "reader_lms_clients", "x")
                .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        );
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("o", "name"),
                ("a", "edition"),
                ("a", "writable"),
                ("a", "person"),
            ])
            .expr_as(Expr::col(("a", "staff")), "manager")
            .expr_as(jobs, "jobs")
            .expr_as(client, "client")
            .expr_as(enrol_actor_teacher(), "teacher")
            .expr_as(participant, "participant")
            .expr_as(confirmed, "confirmed")
            .expr_as(Expr::col(("e", "status")), "own_status")
            .expr_as(premium, "premium")
            .from_as(("private", "paths_course_access"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("a", "course")),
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
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("e", "user_id")).eq(uid())),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(
                Expr::col(("o", "id"))
                    .is_not_null()
                    .and(
                        Expr::col(("i", "edition"))
                            .ne("internal")
                            .or(Expr::col(("i", "enabled")))
                            .or(Expr::col(("a", "staff")).and(timeline.clone())),
                    )
                    .or(Expr::col(("r", "organisation_id"))
                        .is_null()
                        .and(Expr::col(("a", "edition")).eq("internal"))
                        .and(timeline)),
            )
            .take()
    }

    pub(super) fn enrol_course() -> SelectStatement {
        let learner_status = Expr::col(("c", "own_status"))
            .is_in(["enrolled", "completed"])
            .is(true);
        let learner = Expr::col(("c", "participant")).and(learner_status);
        Query::select()
            .column(("c", Asterisk))
            .expr_as(
                Expr::col(("c", "manager")).or(Expr::col(("c", "teacher"))),
                "staff",
            )
            .expr_as(learner, "learner")
            .from_as(("private", "enrol_context"), "c")
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "client")))
                    .or(Expr::col(("c", "teacher")))
                    .or(Expr::col(("c", "participant"))),
            )
            .take()
    }

    pub(super) fn enrol_people() -> SelectStatement {
        let participant_role = Expr::exists(
            one("public", "user_roles", "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).eq("participant"))
                .take(),
        );
        Query::select()
            .columns([
                ("p", "id"),
                ("p", "display_name"),
                ("p", "luminovia_user_id"),
            ])
            .from_as(("private", "enrol_course"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "organisation_id"))
                    .equals(("c", "organisation_id"))
                    .and(Expr::col(("m", "status")).eq("active")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "client")))
                    .or(Expr::col(("p", "id")).eq(uid())),
            )
            .and_where(participant_role)
            .take()
    }

    pub(super) fn enrol_roster() -> SelectStatement {
        Query::select()
            .columns([
                ("e", "user_id"),
                ("p", "display_name"),
                ("e", "status"),
                ("e", "updated_at"),
            ])
            .from_as(("private", "enrol_course"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id")).equals(("c", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("e", "user_id")),
            )
            .and_where(
                Expr::col(("c", "manager")).or(Expr::col(("c", "client")).and(
                    Expr::col(("p", "id")).in_subquery(
                        Query::select()
                            .column("id")
                            .from(("private", "enrol_people"))
                            .take(),
                    ),
                )),
            )
            .take()
    }

    pub(super) fn enrol_slots() -> SelectStatement {
        Query::select()
            .columns([("s", "starts_at"), ("s", "ends_at")])
            .from_as(("private", "enrol_course"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("c", "id")),
            )
            .and_where(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "client")))
                    .or(Expr::col(("c", "learner")).and(Expr::col(("c", "confirmed")))),
            )
            .take()
    }

    pub(super) fn enrol_target() -> SelectStatement {
        Query::select()
            .columns([("c", "id"), ("c", "person"), ("c", "organisation_id")])
            .from_as(("private", "enrol_course"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "enrol_people"),
                "p",
                Expr::col(("p", "id")).equals(("c", "person")),
            )
            .and_where(Expr::col(("c", "writable")))
            .and_where(
                crate::commands::path()
                    .eq("/rpc/manage_course_enrolment")
                    .and(Expr::col(("c", "manager")).or(Expr::col(("c", "client"))))
                    .or(crate::commands::path()
                        .eq("/rpc/cancel_own_course_enrolment")
                        .and(Expr::col(("c", "confirmed")))
                        .and(Expr::col(("c", "person")).eq(uid()))),
            )
            .take()
    }

    pub(super) fn enrol_claims() -> SelectStatement {
        Query::select()
            .column(("c", "id"))
            .from_as(("private", "enrol_target"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("t", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("t", "person")))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .take()
    }

    pub(super) fn enrol_premium() -> SelectStatement {
        Query::select()
            .column(("c", Asterisk))
            .from_as(("private", "enrol_course"), "c")
            .and_where(Expr::col(("c", "premium")))
            .and_where(
                Expr::col(("c", "staff"))
                    .or(Expr::col(("c", "client")))
                    .or(Expr::col(("c", "learner"))),
            )
            .take()
    }

    pub(super) fn enrol_welcome() -> SelectStatement {
        Query::select()
            .columns([
                ("w", "version"),
                ("w", "description"),
                ("w", "objectives"),
                ("w", "joining_instructions"),
                ("w", "heading"),
                ("w", "welcome_message"),
                ("w", "schedule_information"),
                ("w", "contact_instructions"),
                ("w", "protect_instructions"),
                ("w", "attachment_ids"),
                ("w", "published_at"),
            ])
            .from_as(("private", "course_welcome_revisions"), "w")
            .join_as(
                JoinType::InnerJoin,
                ("private", "enrol_premium"),
                "c",
                Expr::col(("c", "id")).equals(("w", "course_run_id")),
            )
            .take()
    }

    pub(super) fn enrol_resource_fences() -> SelectStatement {
        let target = Expr::col(("op", "target_id"));
        let resource = target
            .clone()
            .equals(("x", "created_by"))
            .or(target.clone().equals(("x", "run_id")))
            .or(target.clone().equals(("x", "version_id")))
            .or(target.clone().equals(("x", "id")))
            .or(target.clone().equals(("r", "organisation_id")))
            .or(target.equals(("r", "template_id")));
        Query::select()
            .column(("x", "id"))
            .from_as(("private", "course_resources"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("private", "enrol_premium"),
                "c",
                Expr::col(("c", "id")).equals(("x", "run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("c", "id")),
            )
            .and_where(Expr::exists(
                one("private", "deletion_operations", "op")
                    .and_where(Expr::col(("op", "status")).ne("completed"))
                    .and_where(resource)
                    .take(),
            ))
            .take()
    }

    pub(super) fn enrol_jobs() -> SelectStatement {
        Query::select()
            .columns([("j", "id"), ("j", "title")])
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "enrol_premium"),
                "c",
                Expr::col(("c", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_visible_jobs"),
                "v",
                Expr::col(("v", "id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("c", "edition")).eq("internal"))
            .take()
    }

    pub(super) fn enrol_instructors() -> SelectStatement {
        Query::select()
            .distinct()
            .columns([("p", "id"), ("p", "display_name")])
            .from_as(("private", "enrol_jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "a",
                Expr::col(("a", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("a", "lecturer_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(Expr::col(("a", "status")).eq("confirmed"))
            .take()
    }

    pub(super) fn enrol_rooms() -> SelectStatement {
        Query::select()
            .columns([("r", "id"), ("r", "title")])
            .from_as(("public", "chat_rooms"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("r", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "enrol_premium"),
                "c",
                Expr::col(("c", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_task_rooms"),
                "a",
                Expr::col(("a", "id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("c", "edition")).eq("internal"))
            .and_where(Expr::col(("r", "kind")).eq("lecturer_course"))
            .take()
    }

    pub(super) fn enrol_events() -> SelectStatement {
        let mut events = Query::select()
            .columns([("a", "id"), ("a", "created_at")])
            .expr_as(Expr::col(("a", "action")).cast_as("text"), "action")
            .expr_as(
                Expr::col(("a", "details")).binary(PgBinOper::GetJsonField, "created"),
                "created",
            )
            .expr_as(
                Expr::col(("a", "details")).binary(PgBinOper::GetJsonField, "milestone"),
                "milestone",
            )
            .from_as(("public", "audit_events"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "enrol_course"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("a", "resource_id"))
                    .and(Expr::col(("c", "staff"))),
            )
            .and_where(Expr::col(("a", "action")).is_in([
                "course.run.saved",
                "course.run.duplicated",
                "course.visibility.changed",
                "course.class.changed",
                "course.series.pattern_changed",
                "academy.course.schedule_updated",
                "academy.course.published",
                "academy.course.capacity_updated",
            ]))
            .take();
        let null_json = Expr::val(Option::<String>::None).cast_as("jsonb");
        events.union(
            UnionType::All,
            Query::select()
                .columns([("e", "id"), ("e", "created_at")])
                .expr_as(Expr::col(("e", "event_type")).cast_as("text"), "event_type")
                .expr(null_json.clone())
                .expr(null_json.clone())
                .from_as(("private", "enrol_course"), "c")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "course_run_id")).equals(("c", "id")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "a",
                    Expr::col(("a", "job_id")).equals(("j", "id")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "claim_events"),
                    "e",
                    Expr::col(("e", "claim_id")).equals(("a", "id")),
                )
                .and_where(Expr::col(("c", "edition")).eq("internal"))
                .and_where(Expr::col(("c", "manager")))
                .and_where(Expr::col(("c", "jobs")))
                .and_where(Expr::col(("e", "event_type")).is_in(["confirmed", "cancelled"]))
                .take(),
        );
        events.union(
            UnionType::All,
            Query::select()
                .columns([("e", "id"), ("e", "created_at")])
                .expr_as(Expr::col(("e", "action")).cast_as("text"), "action")
                .expr(null_json.clone())
                .expr(null_json)
                .from_as(("private", "enrol_course"), "c")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "academy_course_instructors"),
                    "i",
                    Expr::col(("i", "course_id")).equals(("c", "id")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "audit_events"),
                    "e",
                    Expr::col(("e", "resource_id")).equals(("i", "claim_id")),
                )
                .and_where(Expr::col(("c", "edition")).ne("internal"))
                .and_where(Expr::col(("c", "manager")))
                .and_where(
                    Expr::col(("e", "action"))
                        .is_in(["academy.instructor.assigned", "academy.instructor.released"]),
                )
                .take(),
        );
        events
    }

    #[test]
    fn timeline_for_active_company_runs_is_independent_of_lms_for_managers_only() {
        use sea_query::PostgresQueryBuilder;
        let context = enrol_context().to_string(PostgresQueryBuilder);
        let (company, unassigned) = context
            .rsplit_once(r#""r"."organisation_id" IS NULL"#)
            .unwrap();
        assert!(company.contains(r#""r"."archived_at" IS NULL"#));
        assert!(company.contains(r#""o"."id" IS NOT NULL"#));
        assert!(
            company.contains(r#""i"."enabled" OR ("a"."staff" AND "#),
            "{context}"
        );
        assert!(company.contains("'/rpc/course_timeline'"));
        assert!(unassigned.contains("'/rpc/course_timeline'"));
    }

    #[test]
    fn enrolment_views_preserve_user_scope_and_event_union_shapes() {
        use sea_query::PostgresQueryBuilder;
        let context = enrol_context().to_string(PostgresQueryBuilder);
        let course = enrol_course().to_string(PostgresQueryBuilder);
        let people = enrol_people().to_string(PostgresQueryBuilder);
        let roster = enrol_roster().to_string(PostgresQueryBuilder);
        let slots = enrol_slots().to_string(PostgresQueryBuilder);
        let target = enrol_target().to_string(PostgresQueryBuilder);
        let claims = enrol_claims().to_string(PostgresQueryBuilder);
        let premium = enrol_premium().to_string(PostgresQueryBuilder);
        let welcome = enrol_welcome().to_string(PostgresQueryBuilder);
        let fences = enrol_resource_fences().to_string(PostgresQueryBuilder);
        let jobs = enrol_jobs().to_string(PostgresQueryBuilder);
        let instructors = enrol_instructors().to_string(PostgresQueryBuilder);
        let rooms = enrol_rooms().to_string(PostgresQueryBuilder);
        let events = enrol_events().to_string(PostgresQueryBuilder);
        assert!(context.contains("paths_course_access") && context.contains("course_timeline"));
        assert!(context.contains("academy_course_instructors") && context.contains("own_status"));
        assert!(course.contains("IS TRUE") && course.contains(r#"AS "learner""#));
        assert!(
            people.contains("company_participant_memberships") && people.contains("participant")
        );
        assert!(roster.contains("enrol_people") && slots.contains("confirmed"));
        assert!(
            target.contains("manage_course_enrolment")
                && target.contains("cancel_own_course_enrolment")
        );
        assert!(claims.contains("job_claims") && claims.contains("lecturer_id"));
        assert!(premium.contains("premium") && welcome.contains("attachment_ids"));
        assert!(fences.contains("deletion_operations") && fences.contains("version_id"));
        assert!(jobs.contains("reader_visible_jobs") && instructors.contains("DISTINCT"));
        assert!(rooms.contains("reader_task_rooms") && events.contains("UNION ALL"));
        assert!(
            events.contains("academy.instructor.released") && events.contains("course.run.saved")
        );
    }
}
mod write {
    use crate::commands::{Commands, member, path, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let target_access = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "enrol_target"))
                .take(),
        );
        c.install_built(
            "enrol_lock_",
            target_access.clone(),
            &[
                (
                    "course",
                    "id",
                    "public.course_runs",
                    member("id", "enrol_target", "id"),
                    "select,update(id)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    member("id", "enrol_target", "organisation_id"),
                    "select,update(id)",
                ),
                (
                    "profile",
                    "id",
                    "public.profiles",
                    member("id", "enrol_target", "person"),
                    "select,update(id)",
                ),
                (
                    "member",
                    "user_id",
                    "private.company_participant_memberships",
                    Expr::tuple([Expr::col("user_id"), Expr::col("organisation_id")])
                        .in_subquery(
                            Query::select()
                                .columns(["person", "organisation_id"])
                                .from(("private", "enrol_target"))
                                .take(),
                        )
                        .and(Expr::col("status").eq("active")),
                    "select,update(user_id)",
                ),
            ],
        )?;
        c.install_built(
        "enrol_write_",
        target_access,
        &[
            (
                "registration",
                "course_run_id,user_id,status,enrolled_by,updated_at,course_content_version,course_completion_policy_version",
                "public.course_enrolments",
                Expr::tuple([Expr::col("course_run_id"), Expr::col("user_id")]).in_subquery(
                    Query::select()
                        .columns(["id", "person"])
                        .from(("private", "enrol_target"))
                        .take(),
                ),
                "select,insert(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version),update(status,updated_at,course_content_version)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.enrolment.changed"))
                    .and(member("resource_id", "enrol_target", "id")),
                "insert",
            ),
            (
                "rooms",
                "id,owner_id",
                "public.chat_rooms",
                Expr::col("kind")
                    .eq("participant_course")
                    .and(member("course_run_id", "enrol_target", "id")),
                "select,update(id)",
            ),
            (
                "members",
                "room_id,user_id,joined_at,removed_at",
                "public.chat_members",
                member("room_id", "enrol_write_rooms", "id")
                    .and(member("user_id", "enrol_target", "person")),
                "select,insert(room_id,user_id),update(joined_at,removed_at)",
            ),
            (
                "origins",
                "room_id,user_id,manual,assignment,unknown",
                "private.participant_chat_origins",
                member("room_id", "enrol_write_rooms", "id")
                    .and(member("user_id", "enrol_target", "person")),
                "select,insert,update(manual,assignment,unknown)",
            ),
        ],
    )?;
        let publish_permission =
            path()
                .eq("/rpc/publish_course_welcome_content")
                .and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from(("private", "enrol_premium"))
                        .and_where(Expr::col("writable"))
                        .and_where(Expr::col("staff").or(Expr::col("client")))
                        .take(),
                ));
        c.install_built(
        "enrol_publish_",
        publish_permission,
        &[
            (
                "course",
                "id",
                "public.course_runs",
                member("id", "enrol_premium", "id"),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                member("id", "enrol_premium", "organisation_id"),
                "select,update(id)",
            ),
            (
                "settings",
                "organisation_id",
                "private.company_premium_settings",
                member("organisation_id", "enrol_premium", "organisation_id")
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "welcome",
                "course_run_id,version,description,objectives,joining_instructions,heading,welcome_message,schedule_information,contact_instructions,protect_instructions,attachment_ids,published_by",
                "private.course_welcome_revisions",
                member("course_run_id", "enrol_premium", "id")
                    .and(Expr::col("published_by").eq(uid())),
                "insert",
            ),
        ],
    )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn enrolment_writes_keep_target_pair_and_publish_gates() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("writer_fixture"));
            commands(&mut c).unwrap();
            let sql = String::from_utf8(output).unwrap();
            for name in [
                "enrol_lock_course",
                "enrol_lock_member",
                "enrol_write_registration",
                "enrol_write_rooms",
                "enrol_write_members",
                "enrol_write_origins",
                "enrol_publish_welcome",
            ] {
                assert!(sql.contains(name), "missing {name}");
            }
            assert!(sql.contains("course_content_version"));
            assert!(sql.contains("participant_course"));
            assert!(sql.contains("publish_course_welcome_content"));
            assert!(sql.contains("published_by"));
            assert!(sql.contains("grant select,insert,update(manual,assignment,unknown) on private.enrol_write_origins to authenticated;"));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("enrol_context", read::enrol_context()),
    built_view!("enrol_course", read::enrol_course()),
    built_view!("enrol_people", read::enrol_people()),
    built_view!("enrol_roster", read::enrol_roster()),
    built_view!("enrol_slots", read::enrol_slots()),
    built_view!("enrol_target", read::enrol_target()),
    built_view!("enrol_claims", read::enrol_claims()),
    built_view!("enrol_premium", read::enrol_premium()),
    built_view!("enrol_welcome", read::enrol_welcome()),
    built_view!("enrol_welcome_files", enrol_welcome_files()),
    built_view!("enrol_resource_fences", read::enrol_resource_fences()),
    built_view!("enrol_jobs", read::enrol_jobs()),
    built_view!("enrol_instructors", read::enrol_instructors()),
    built_view!("enrol_rooms", read::enrol_rooms()),
    built_view!("enrol_events", read::enrol_events()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

fn enrol_welcome_files() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType, Query};
    Query::select()
        .columns([
            ("x", "id"),
            ("x", "audience"),
            ("c", "staff"),
            ("c", "learner"),
        ])
        .from_as(("private", "course_resources"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "enrol_premium"),
            "c",
            Expr::col(("c", "id")).equals(("x", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("x", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(crate::materials::material_file_filters())
        .take()
}
