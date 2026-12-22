//! Each operation sees only its current run, assignments and people. Revision
//! and report scopes are separate from the ability to create a new signature.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

fn attendance_evidence() -> SelectStatement {
    let mut internal = Query::select()
        .column(("e", "id"))
        .expr_as(Expr::col(("r", "id")), "resource_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "original_name")), "name")
        .column(("e", "attached_at"))
        .from_as(("private", "att_session"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance_evidence"),
            "e",
            Expr::col(("e", "session_id")).equals(("t", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_resources"),
            "r",
            Expr::col(("r", "id"))
                .equals(("e", "resource_id"))
                .and(Expr::col(("r", "run_id")).equals(("t", "run_id")))
                .and(Expr::col(("r", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("e", "version_id"))
                .and(Expr::col(("v", "id")).equals(("r", "version_id")))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("t", "route")).eq("/rpc/course_session_register"))
        .and_where(Expr::col(("t", "edition")).eq("internal"))
        .and_where(Expr::col(("t", "premium")))
        .take();
    let external = Query::select()
        .column(("e", "id"))
        .expr_as(
            Expr::val(Option::<String>::None).cast_as("uuid"),
            "resource_id",
        )
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "original_name")), "name")
        .column(("e", "attached_at"))
        .from_as(("private", "att_session"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance_evidence"),
            "e",
            Expr::col(("e", "session_id"))
                .equals(("t", "id"))
                .and(Expr::col(("e", "source")).eq("academy_scan")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_course_material_intake"),
            "x",
            Expr::col(("x", "run_id"))
                .equals(("t", "run_id"))
                .and(Expr::col(("x", "session_id")).equals(("e", "session_id")))
                .and(Expr::col(("x", "version_id")).equals(("e", "version_id")))
                .and(Expr::col(("x", "purpose")).eq("attendance_evidence")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("x", "version_id"))
                .and(Expr::col(("v", "sha256")).equals(("x", "expected_sha256")))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "version")).eq(1)),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("d", "status")).eq("clean"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("t", "route")).eq("/rpc/course_session_register"))
        .and_where(
            Expr::col(("t", "edition"))
                .ne("internal")
                .or(Expr::col(("t", "premium")).not()),
        )
        .and_where(crate::file_receipts::accepted(Expr::col(("t", "edition"))))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("v", "uploaded_by")))
        .and_where(crate::outline_dao::deletion_operation().not())
        .and_where(crate::outline_dao::storage_fence().not())
        .take();
    internal.union(UnionType::All, external).take()
}
mod lesson {
    //! Scope lesson history separately from the permission to sign a new revision.
    //! Rust checks the end instant, and the write boundary rechecks it on insert.
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement, UnionType};

    fn blocked(teacher: (&'static str, &'static str)) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_lecturer_blocks"), "b")
                .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("b", "lecturer_id")).equals(teacher))
                .and_where(Expr::col(("b", "blocked")))
                .take(),
        )
    }
    pub(super) fn att_lesson_scope_rows() -> SelectStatement {
        let own = Expr::col(("a", "own")).and(Expr::col(("c", "lecturer_id")).equals(("a", "id")));
        let management = Expr::col(("a", "management"));
        let customer = Expr::col(("a", "customer")).and(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_lms_clients"), "x")
                .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        ));
        let signable = own
            .clone()
            .and(Expr::col(("c", "status")).eq("confirmed"))
            .and(Expr::col(("s", "released_at")).is_null())
            .and(Expr::col(("r", "archived_at")).is_null())
            .and(blocked(("c", "lecturer_id")).not());
        Query::select()
            .column(("s", "id"))
            .expr_as(Expr::col(("r", "id")), "course_run_id")
            .columns([("r", "organisation_id"), ("j", "title")])
            .expr_as(Expr::col(("p", "display_name")), "lecturer_name")
            .columns([("s", "starts_at"), ("s", "ends_at"), ("j", "time_zone")])
            .expr_as(own.clone(), "own")
            .column(("a", "management"))
            .expr_as(customer.clone(), "customer")
            .expr_as(signable, "signable")
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("s", "claim_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "att_lesson_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(own.or(management).or(customer))
            .take()
    }
    const FIELDS: [&str; 8] = [
        "revision",
        "lecturer_name",
        "scheduled_start",
        "scheduled_end",
        "time_zone",
        "topic",
        "description",
        "signed_at",
    ];

    pub(super) fn att_lesson_versions() -> SelectStatement {
        let own = Expr::col(("s", "own")).and(Expr::col(("v", "lecturer_id")).eq(uid()));
        let customer = Expr::col(("s", "customer"))
            .and(Expr::col(("v", "organisation_id")).equals(("s", "organisation_id")));
        Query::select()
            .column(("v", "session_id"))
            .columns(FIELDS.map(|f| ("v", f)))
            .from_as(("private", "att_lesson_scope_rows"), "s")
            .join_as(
                InnerJoin,
                ("private", "course_lesson_log_versions"),
                "v",
                Expr::col(("v", "session_id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("v", "course_run_id")).equals(("s", "course_run_id"))),
            )
            .and_where(own.or(Expr::col(("s", "management"))).or(customer))
            .take()
    }
    pub(super) fn att_sign_scope() -> SelectStatement {
        Query::select()
            .columns([("s", "id"), ("s", "claim_id")])
            .expr_as(Expr::col(("r", "id")), "course_run_id")
            .columns([
                ("r", "organisation_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("j", "time_zone"),
            ])
            .expr_as(blocked(("a", "id")), "blocked")
            .from_as(("private", "att_keys"), "a")
            .join_as(
                InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "id"))
                    .equals(("a", "session_key"))
                    .and(Expr::col(("s", "released_at")).is_null()),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("s", "claim_id"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("j", "course_run_id"))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .and_where(Expr::col(("a", "edition")).eq("internal"))
            .and_where(Expr::col(("a", "enabled")))
            .and_where(Expr::col(("a", "teacher")))
            .and_where(Expr::col(("a", "route")).eq("/rpc/sign_course_lesson_log"))
            .take()
    }
    fn revisions(scope: &'static str) -> SelectStatement {
        Query::select()
            .columns([("v", "session_id"), ("v", "revision")])
            .from_as(("private", "course_lesson_log_versions"), "v")
            .join_as(
                InnerJoin,
                ("private", scope),
                "s",
                Expr::col(("s", "id")).equals(("v", "session_id")),
            )
            .take()
    }
    pub(super) fn att_revision_numbers() -> SelectStatement {
        revisions("att_lesson_scope_rows")
            .and_where(Expr::col(("s", "signable")))
            .union(UnionType::All, revisions("att_sign_scope"))
            .take()
    }
    pub(super) fn att_sign_versions() -> SelectStatement {
        Query::select()
            .columns([
                ("v", "session_id"),
                ("v", "course_run_id"),
                ("v", "organisation_id"),
            ])
            .columns(FIELDS.map(|f| ("v", f)))
            .column(("v", "request_id"))
            .from_as(("private", "course_lesson_log_versions"), "v")
            .and_where(Expr::col(("v", "lecturer_id")).eq(uid()))
            .and_where(Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", "att_sign_scope"))
                    .take(),
            ))
            .take()
    }
}
mod lock {
    use crate::commands::{Commands, scalar_field};
    use sea_query::{Expr, ExprTrait, Query};

    fn exists_keys(predicate: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "att_keys"))
                .and_where(predicate)
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let routes = [
            "/rpc/sign_course_lesson_log",
            "/rpc/save_course_session_attendance",
            "/rpc/import_course_session_attendance",
            "/rpc/inspect_retained_course_attendance",
            "/rpc/confirm_course_sessions",
        ];
        let key_action = |route: &'static str,
                          field: &'static str,
                          action: &'static str,
                          role: Option<&'static str>| {
            let mut q = Query::select();
            q.expr(Expr::val(1))
                .from_as(("private", "att_keys"), "k")
                .and_where(Expr::col(("k", "route")).eq(route))
                .and_where(Expr::col(("audit_events", "resource_id")).equals(("k", field)))
                .and_where(Expr::col(("audit_events", "action")).eq(action));
            if let Some(role) = role {
                q.and_where(Expr::col(("k", role)).eq(true));
            }
            Expr::exists(q.take())
        };
        let events = Expr::col("actor_id").eq(crate::commands::uid()).and(
            key_action(
                "/rpc/sign_course_lesson_log",
                "session_key",
                "course_lesson_log.signed",
                Some("teacher"),
            )
            .or(key_action(
                "/rpc/import_course_session_attendance",
                "session_key",
                "course.attendance_imported",
                None,
            ))
            .or(key_action(
                "/rpc/inspect_retained_course_attendance",
                "run_key",
                "course.retained_attendance_inspected",
                Some("admin"),
            ))
            .or(key_action(
                "/rpc/confirm_course_sessions",
                "run_key",
                "course.preparation.sessions_confirmed",
                Some("manager"),
            )),
        );
        c.install_built(
            "att_lock_",
            exists_keys(Expr::col("route").is_in(routes)),
            &[
                (
                    "actor",
                    "id,display_name",
                    "public.profiles",
                    Expr::col("id")
                        .eq(crate::commands::uid())
                        .and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "user_id,role",
                    "public.user_roles",
                    Expr::col("user_id").eq(crate::commands::uid()),
                    "select,update(user_id)",
                ),
                (
                    "platform",
                    "singleton",
                    "private.platform_lms_settings",
                    Expr::col("singleton").and(Expr::col("enabled")),
                    "select,update(singleton)",
                ),
                (
                    "events",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    events,
                    "insert",
                ),
            ],
        )?;

        let ready_gate = exists_keys(
            Expr::col("manager")
                .and(Expr::col("edition").eq("internal"))
                .and(Expr::col("route").eq("/rpc/confirm_course_sessions")),
        );
        let run_key = scalar_field("att_keys", "run_key");
        c.install_built(
            "att_ready_",
            ready_gate,
            &[
                (
                    "run",
                    "id",
                    "public.course_runs",
                    Expr::col("id")
                        .eq(run_key.clone())
                        .and(Expr::col("archived_at").is_null()),
                    "select,update(id)",
                ),
                (
                    "settings",
                    concat!(
                        "course_run_id,version,confirmed_schedule,confirmed_staffing,",
                        "confirmed_by,confirmed_at,updated_at",
                    ),
                    "private.course_readiness_settings",
                    Expr::col("course_run_id").eq(run_key.clone()),
                    concat!(
                        "select,insert(course_run_id),update(version,",
                        "confirmed_schedule,confirmed_staffing,confirmed_by,",
                        "confirmed_at,updated_at)",
                    ),
                ),
                (
                    "requests",
                    "actor_id,request_id,payload,result",
                    "private.course_readiness_requests",
                    Expr::col("actor_id").eq(crate::commands::uid()),
                    "select,insert",
                ),
                (
                    "events",
                    "course_run_id,actor_id,action,details",
                    "private.course_readiness_events",
                    Expr::col("course_run_id")
                        .eq(run_key)
                        .and(Expr::col("actor_id").eq(crate::commands::uid()))
                        .and(Expr::col("action").eq("sessions_confirmed")),
                    "insert",
                ),
            ],
        )?;
        Ok(())
    }
}
mod register {
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn att_session() -> SelectStatement {
        Query::select()
            .columns([("t", "id"), ("t", "starts_at"), ("t", "ends_at")])
            .expr_as(Expr::col(("s", "id")), "run_id")
            .columns([
                ("s", "session_key"),
                ("s", "manager"),
                ("s", "teacher"),
                ("s", "organisation_id"),
                ("s", "edition"),
                ("s", "time_zone"),
                ("s", "route"),
                ("s", "premium"),
                ("s", "user_key"),
            ])
            .from_as(("private", "att_scope"), "s")
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "t",
                Expr::col(("t", "id"))
                    .equals(("s", "session_key"))
                    .and(Expr::col(("t", "course_run_id")).equals(("s", "id"))),
            )
            .take()
    }
    pub(super) fn att_marks() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("t", "id")), "session_id")
            .columns([
                ("t", "starts_at"),
                ("t", "ends_at"),
                ("m", "run_id"),
                ("m", "user_id"),
                ("a", "state"),
                ("a", "register_status"),
                ("a", "minutes"),
                ("a", "arrival_at"),
                ("a", "departure_at"),
                ("a", "staff_note"),
                ("a", "version"),
            ])
            .from_as(("private", "att_members"), "m")
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "t",
                Expr::col(("t", "course_run_id")).equals(("m", "run_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "course_attendance"),
                "a",
                Expr::col(("a", "session_id"))
                    .equals(("t", "id"))
                    .and(Expr::col(("a", "user_id")).equals(("m", "user_id"))),
            )
            .join_as(
                InnerJoin,
                ("private", "att_keys"),
                "k",
                Expr::col(("k", "route"))
                    .eq("/rpc/course_attendance_summary")
                    .or(Expr::col(("k", "session_key")).equals(("t", "id"))),
            )
            .take()
    }
    pub(super) fn att_audit() -> SelectStatement {
        let member = Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "p")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "role")).eq("participant")),
            )
            .join_as(
                InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("m", "organisation_id")).equals(("t", "organisation_id")))
                    .and(Expr::col(("m", "status")).eq("active")),
            )
            .and_where(Expr::col(("p", "id")).equals(("a", "user_id")))
            .and_where(Expr::col(("p", "active")))
            .take();
        Query::select()
            .columns([
                ("a", "id"),
                ("a", "user_id"),
                ("a", "actor_id"),
                ("a", "old_state"),
                ("a", "new_state"),
                ("a", "reason"),
                ("a", "created_at"),
            ])
            .from_as(("private", "course_attendance_audit"), "a")
            .join_as(
                InnerJoin,
                ("private", "att_session"),
                "t",
                Expr::col(("t", "id")).equals(("a", "session_id")),
            )
            .and_where(Expr::col(("t", "route")).eq("/rpc/course_session_register"))
            .and_where(
                Expr::col(("t", "manager"))
                    .or(Expr::col(("t", "teacher")))
                    .or(Expr::col(("t", "edition")).ne("internal")),
            )
            .and_where(Expr::col(("t", "manager")).or(Expr::exists(member)))
            .take()
    }
}
mod retained {
    use crate::commands::Commands;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn att_completions() -> SelectStatement {
        let members = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "att_members"), "m")
            .and_where(Expr::col(("m", "run_id")).equals(("r", "run_id")))
            .and_where(Expr::col(("m", "user_id")).equals(("r", "user_id")))
            .take();
        Query::select()
            .column(("r", "user_id"))
            .from_as(("private", "course_completion_records"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "att_session"),
                "s",
                Expr::col(("s", "run_id"))
                    .equals(("r", "run_id"))
                    .and(Expr::col(("s", "user_key")).equals(("r", "user_id"))),
            )
            .and_where(Expr::col(("r", "revoked_at")).is_null())
            .and_where(Expr::exists(members))
            .take()
    }
    pub(super) fn att_retained() -> SelectStatement {
        let premium = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "profile_premium"), "p")
            .and_where(Expr::col(("p", "id")).equals(("r", "organisation_id")))
            .take();
        Query::select()
            .columns([("r", "id"), ("r", "organisation_id"), ("r", "time_zone")])
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "att_keys"),
                "k",
                Expr::col(("k", "run_key")).equals(("r", "id")),
            )
            .and_where(Expr::col(("k", "route")).eq("/rpc/inspect_retained_course_attendance"))
            .and_where(Expr::col(("k", "admin")).eq(true))
            .and_where(Expr::col(("k", "edition")).eq("internal"))
            .and_where(Expr::col(("k", "enabled")).eq(true))
            .and_where(Expr::not(Expr::exists(premium)))
            .take()
    }
    pub(super) fn att_retained_marks() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("t", "id")), "session_id")
            .columns([("t", "starts_at"), ("t", "ends_at"), ("a", "user_id")])
            .expr_as(Expr::col(("p", "display_name")), "name")
            .columns([
                ("a", "state"),
                ("a", "register_status"),
                ("a", "arrival_at"),
                ("a", "departure_at"),
            ])
            .expr_as(Expr::col(("a", "staff_note")), "note")
            .from_as(("private", "att_retained"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_sessions"),
                "t",
                Expr::col(("t", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_attendance"),
                "a",
                Expr::col(("a", "session_id")).equals(("t", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("a", "user_id")),
            )
            .take()
    }
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "att_inspect_",
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "att_retained"))
                    .take(),
            ),
            &[
                (
                    "run",
                    "id,time_zone,organisation_id",
                    "public.course_runs",
                    Expr::col("id").eq(Expr::SubQuery(
                        None,
                        Box::new(
                            Query::select()
                                .column("id")
                                .from(("private", "att_retained"))
                                .take()
                                .into(),
                        ),
                    )),
                    "select,update(id)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    Expr::col("id").eq(Expr::SubQuery(
                        None,
                        Box::new(
                            Query::select()
                                .column("organisation_id")
                                .from(("private", "att_retained"))
                                .take()
                                .into(),
                        ),
                    )),
                    "select,update(id)",
                ),
            ],
        )
    }
}
#[path = "attendance/scope.rs"]
mod scope;
mod sign {
    use crate::commands::{path, setting, setting_uuid};
    use crate::reader_scope::grant;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn role(role: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq(role))
                .take(),
        )
    }

    pub(super) fn att_keys() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("i", "edition"), ("i", "enabled")])
            .expr_as(setting_uuid("luminovia.att_run"), "run_key")
            .expr_as(setting_uuid("luminovia.att_session"), "session_key")
            .expr_as(setting_uuid("luminovia.att_user"), "user_key")
            .expr_as(path(), "route")
            .expr_as(grant("courses.manage"), "manager")
            .expr_as(crate::reader_scope::teaching_role(), "teacher")
            .expr_as(role("admin"), "admin")
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "operational")))
            .take()
    }

    pub(super) fn att_lesson_actor() -> SelectStatement {
        let scope = Query::select()
            .expr_as(setting("luminovia.att_lesson_scope"), "scope")
            .take();
        let scope_name = Expr::col(("x", "scope"));
        Query::select()
            .column(("a", "id"))
            .expr_as(
                Expr::col(("a", "teacher")).and(scope_name.clone().is_in(["own", "detail"])),
                "own",
            )
            .expr_as(
                Expr::col(("a", "manager")).and(scope_name.clone().is_in(["management", "detail"])),
                "management",
            )
            .expr_as(scope_name.clone().is_in(["customer", "detail"]), "customer")
            .from_as(("private", "att_keys"), "a")
            .join_lateral(JoinType::InnerJoin, scope, "x", Expr::val(true))
            .and_where(Expr::col(("a", "edition")).eq("internal"))
            .and_where(Expr::col(("a", "enabled")))
            .and_where(
                Expr::col(("a", "route"))
                    .eq("/rpc/course_lesson_log_detail")
                    .and(scope_name.clone().eq("detail"))
                    .or(Expr::col(("a", "route"))
                        .eq("/rpc/course_lesson_log_list")
                        .and(
                            scope_name
                                .clone()
                                .eq("own")
                                .and(Expr::col(("a", "teacher")))
                                .or(scope_name
                                    .clone()
                                    .eq("management")
                                    .and(Expr::col(("a", "manager"))))
                                .or(scope_name.eq("customer").and(role("client"))),
                        )),
            )
            .take()
    }
}
mod write {
    use crate::commands::{Commands, member, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let install = Expr::col("singleton").and(Expr::col("edition").ne("internal"));
        let run = Expr::col("id")
            .eq(scalar_field("att_session", "run_id"))
            .and(Expr::col("archived_at").is_null());
        let org = Expr::col("id")
            .eq(scalar_field("att_session", "organisation_id"))
            .and(Expr::col("archived_at").is_null());
        let client = Expr::col("user_id")
            .eq(uid())
            .and(Expr::col("organisation_id").eq(scalar_field("att_session", "organisation_id")));
        let session = Expr::col("id")
            .eq(scalar_field("att_session", "id"))
            .and(Expr::col("course_run_id").eq(scalar_field("att_session", "run_id")));
        let profile = Expr::col("id")
            .eq(scalar_field("att_session", "user_key"))
            .and(Expr::col("active"));
        let role = Expr::col("user_id")
            .eq(scalar_field("att_session", "user_key"))
            .and(Expr::col("role").eq("participant"));
        let membership = Expr::col("user_id")
            .eq(scalar_field("att_session", "user_key"))
            .and(
                Expr::col("organisation_id")
                    .eq(scalar_field("att_session", "organisation_id"))
                    .and(Expr::col("status").eq("active")),
            );
        let enrolment = Expr::col("user_id")
            .eq(scalar_field("att_session", "user_key"))
            .and(
                Expr::col("course_run_id")
                    .eq(scalar_field("att_session", "run_id"))
                    .and(Expr::col("status").is_in(["enrolled", "completed"])),
            );
        let mark = Expr::col("session_id")
            .eq(scalar_field("att_session", "id"))
            .and(
                Expr::col("user_id")
                    .eq(scalar_field("att_session", "user_key"))
                    .and(member("user_id", "att_members", "user_id")),
            );
        let audit = Expr::col("actor_id").eq(uid()).and(
            Expr::col("session_id")
                .eq(scalar_field("att_session", "id"))
                .and(
                    Expr::col("user_id")
                        .eq(scalar_field("att_session", "user_key"))
                        .and(member("user_id", "att_members", "user_id")),
                ),
        );
        let allowed = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "att_session"))
                .and_where(Expr::col("route").is_in([
                    "/rpc/save_course_session_attendance",
                    "/rpc/import_course_session_attendance",
                ]))
                .take(),
        );
        c.install_built(
            "att_write_",
            allowed,
            &[
                (
                    "install",
                    "singleton",
                    "private.installation_identity",
                    install,
                    "select,update(singleton)",
                ),
                ("run", "id", "public.course_runs", run, "select,update(id)"),
                (
                    "org",
                    "id",
                    "public.organisations",
                    org,
                    "select,update(id)",
                ),
                (
                    "client",
                    "user_id",
                    "public.client_organisation_memberships",
                    client,
                    "select,update(user_id)",
                ),
                (
                    "session",
                    "id",
                    "public.course_sessions",
                    session,
                    "select,update(id)",
                ),
                (
                    "profile",
                    "id",
                    "public.profiles",
                    profile,
                    "select,update(id)",
                ),
                (
                    "role",
                    "user_id",
                    "public.user_roles",
                    role,
                    "select,update(user_id)",
                ),
                (
                    "membership",
                    "user_id",
                    "private.company_participant_memberships",
                    membership,
                    "select,update(user_id)",
                ),
                (
                    "enrolment",
                    "user_id",
                    "public.course_enrolments",
                    enrolment,
                    "select,update(user_id)",
                ),
                (
                    "mark",
                    "*",
                    "private.course_attendance",
                    mark,
                    concat!(
                        "select,insert(session_id,user_id,state,minutes,",
                        "register_status,arrival_at,departure_at,staff_note),",
                        "update(state,minutes,register_status,arrival_at,",
                        "departure_at,staff_note,version,updated_at)",
                    ),
                ),
                (
                    "audit",
                    "session_id,user_id,actor_id,old_state,new_state,reason",
                    "private.course_attendance_audit",
                    audit,
                    "insert",
                ),
            ],
        )
    }
}
mod write_sign {
    use crate::commands::{Commands, distinct, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Func, Query};

    fn entry() -> Expr {
        let scope = Query::select()
            .expr(1)
            .from_as(("private", "att_sign_scope"), "x")
            .and_where(Expr::col(("x", "blocked")).not())
            .and_where(Expr::col(("x", "id")).equals(("course_lesson_log_versions", "session_id")))
            .and_where(
                Expr::col(("x", "course_run_id"))
                    .equals(("course_lesson_log_versions", "course_run_id")),
            )
            .and_where(
                distinct(
                    Expr::col(("x", "organisation_id")),
                    Expr::col(("course_lesson_log_versions", "organisation_id")),
                )
                .not(),
            )
            .and_where(
                Expr::col(("x", "starts_at"))
                    .equals(("course_lesson_log_versions", "scheduled_start")),
            )
            .and_where(
                Expr::col(("x", "ends_at")).equals(("course_lesson_log_versions", "scheduled_end")),
            )
            .and_where(Expr::col(("x", "ends_at")).lte(Func::cust("statement_timestamp")))
            .take();
        Expr::col("lecturer_id").eq(uid()).and(Expr::exists(scope))
    }
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let claim = Expr::col("id")
            .eq(scalar_field("att_sign_scope", "claim_id"))
            .and(
                Expr::col("lecturer_id")
                    .eq(uid())
                    .and(Expr::col("status").eq("confirmed")),
            );
        let session = Expr::col("id")
            .eq(scalar_field("att_sign_scope", "id"))
            .and(Expr::col("released_at").is_null());
        let entry = entry();
        let allowed = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "att_sign_scope"))
                .take(),
        );
        c.install_built(
            "att_sign_",
            allowed,
            &[
                (
                    "claim",
                    "id",
                    "public.job_claims",
                    claim,
                    "select,update(id)",
                ),
                (
                    "session",
                    "id",
                    "public.assignment_sessions",
                    session,
                    "select,update(id)",
                ),
                (
                    "entry",
                    concat!(
                        "session_id,revision,course_run_id,organisation_id,",
                        "lecturer_id,lecturer_name,scheduled_start,scheduled_end,",
                        "time_zone,topic,description,request_id,signed_at",
                    ),
                    "private.course_lesson_log_versions",
                    entry,
                    concat!(
                        "select,insert(session_id,revision,course_run_id,",
                        "organisation_id,lecturer_id,lecturer_name,scheduled_start,",
                        "scheduled_end,time_zone,topic,description,request_id)",
                    ),
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("att_keys", sign::att_keys()),
    built_view!("att_lesson_actor", sign::att_lesson_actor()),
    built_view!("att_lesson_scope_rows", lesson::att_lesson_scope_rows()),
    built_view!("att_lesson_versions", lesson::att_lesson_versions()),
    built_view!("att_sign_scope", lesson::att_sign_scope()),
    built_view!("att_revision_numbers", lesson::att_revision_numbers()),
    built_view!("att_sign_versions", lesson::att_sign_versions()),
    built_view!("att_scope", scope::att_scope()),
    built_view!("att_class", scope::att_class()),
    built_view!("att_runs", scope::att_runs()),
    built_view!("att_members", scope::att_members()),
    built_view!("att_session", register::att_session()),
    built_view!("att_marks", register::att_marks()),
    built_view!("att_audit", register::att_audit()),
    built_view!("att_evidence", attendance_evidence()),
    built_view!("att_completions", retained::att_completions()),
    built_view!("att_retained", retained::att_retained()),
    built_view!("att_retained_marks", retained::att_retained_marks()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    lock::commands(c)?;
    write_sign::commands(c)?;
    retained::commands(c)?;
    write::commands(c)
}

#[test]
fn attendance_rollup_deduplicates_runs_and_signatures_keep_the_time_gate() {
    use sea_query::PostgresQueryBuilder;
    let runs = scope::att_runs().to_string(PostgresQueryBuilder);
    assert!(runs.contains(" UNION ") && !runs.contains(" UNION ALL "));
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("attendance_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let entry = sql
        .split_once("create or replace view private.att_sign_entry ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    assert!(entry.contains(r#""x"."ends_at" <= statement_timestamp()"#));
    assert!(entry.contains(r#""course_lesson_log_versions"."organisation_id""#));
    assert!(entry.contains("IS DISTINCT FROM"));
}
