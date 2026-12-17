//! Workspace reads, scoped to the current course and reader capabilities.
use crate::commands::{path, setting_uuid, uid};
use crate::reader_scope::grant;
use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType::*, Query, SelectStatement};

fn one() -> Expr {
    Expr::val(1)
}
fn now() -> Expr {
    Expr::from(Func::cust("pg_catalog.statement_timestamp"))
}
fn exists(table: (&'static str, &'static str), alias: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(one())
            .from_as(table, alias)
            .and_where(predicate)
            .take(),
    )
}
fn teacher_for(run: Expr, org: Expr, actor: Expr, edition: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(one())
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("c", "lecturer_id")).eq(actor.clone()))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .and_where(Expr::col(("j", "course_run_id")).eq(run.clone()))
            .and_where(crate::reader_scope::teaching_role())
            .and_where(Expr::not(exists(
                ("private", "reader_company_blocks"),
                "b",
                Expr::col(("b", "organisation_id")).eq(org.clone()),
            )))
            .and_where(
                edition.eq("internal").or(Expr::exists(
                    Query::select()
                        .expr(one())
                        .from_as(("private", "academy_course_instructors"), "t")
                        .and_where(Expr::col(("t", "course_id")).eq(run))
                        .and_where(Expr::col(("t", "claim_id")).equals(("c", "id")))
                        .and_where(Expr::col(("t", "instructor_id")).eq(actor))
                        .and_where(Expr::col(("t", "released_at")).is_null())
                        .take(),
                )),
            )
            .take(),
    )
}
fn active_standard(
    edition: Expr,
    enabled: Expr,
    starts: Expr,
    grace: Expr,
    licensed: Expr,
) -> Expr {
    edition.clone().eq("internal").and(enabled).or(edition
        .ne("internal")
        .and(starts.lte(now()))
        .and(now().lt(grace))
        .and(licensed))
}
fn module_lms() -> Expr {
    Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"))
}

pub(super) fn reader_ws_scope() -> SelectStatement {
    let standard = Expr::exists(
        Query::select()
            .expr(one())
            .from_as(("public", "organisations"), "o")
            .and_where(Expr::col(("o", "id")).eq(Expr::col(("r", "organisation_id"))))
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .and_where(active_standard(
                Expr::col(("i", "edition")),
                Expr::col(("i", "enabled")),
                Expr::col(("i", "starts_at")),
                Expr::col(("i", "grace_until")),
                Expr::col(("i", "licensed_release")).eq(Expr::col(("i", "installed_release"))),
            ))
            .take(),
    );
    let has_standard = Expr::col(("enabled", "standard"));
    let manager = grant("courses.manage");
    let teacher = teacher_for(
        Expr::col(("r", "id")),
        Expr::col(("r", "organisation_id")),
        uid(),
        Expr::col(("i", "edition")),
    );
    let client = exists(
        ("private", "reader_lms_clients"),
        "cl",
        Expr::col(("cl", "organisation_id")).eq(Expr::col(("r", "organisation_id"))),
    );
    let learner = Expr::exists(
        Query::select()
            .expr(one())
            .from_as(("public", "course_enrolments"), "e")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("u", "role")).eq("participant")),
            )
            .join_as(
                InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "user_id"))
                    .equals(("e", "user_id"))
                    .and(
                        Expr::col(("m", "organisation_id")).eq(Expr::col(("r", "organisation_id"))),
                    )
                    .and(Expr::col(("m", "status")).eq("active")),
            )
            .and_where(Expr::col(("e", "user_id")).eq(uid()))
            .and_where(Expr::col(("e", "course_run_id")).eq(Expr::col(("r", "id"))))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .take(),
    );
    let premium = Expr::col(("i", "edition"))
        .eq("internal")
        .and(exists(
            ("private", "company_premium_settings"),
            "p",
            Expr::col(("p", "organisation_id"))
                .eq(Expr::col(("r", "organisation_id")))
                .and(Expr::col(("p", "enabled")).and(Expr::col(("p", "activation")))),
        ))
        .or(Expr::col(("i", "edition"))
            .ne("internal")
            .and(Func::coalesce([module_lms(), Expr::val(false)])));
    let disclosed = exists(
        ("private", "reader_customer_runs"),
        "v",
        Expr::col(("v", "id")).eq(Expr::col(("r", "id"))),
    );
    let identity = exists(
        ("private", "reader_identity"),
        "identity",
        Expr::col(("identity", "operational")).or(Expr::col(("identity", "participant"))),
    );
    let target = Expr::col(("r", "id")).eq(setting_uuid("luminovia.workspace_run"));
    let listing = path().eq("/rpc/my_course_workspaces").and(
        Expr::col(("i", "edition"))
            .ne("internal")
            .or(Expr::col(("i", "enabled"))),
    );
    let outer = Query::select()
        .columns([("r", "id"), ("r", "organisation_id")])
        .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
        .expr_as(
            Func::coalesce([
                Expr::col(("i", "edition"))
                    .eq("internal")
                    .or(now().lt(Expr::col(("i", "expires_at")))),
                Expr::val(false),
            ]),
            "writable",
        )
        .expr_as(manager, "manager")
        .expr_as(teacher, "teacher")
        .expr_as(client, "client")
        .expr_as(has_standard.clone().and(learner), "learner")
        .expr_as(has_standard.clone(), "standard")
        .expr_as(has_standard.and(premium), "premium")
        .expr_as(disclosed, "disclosed")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .join_lateral(
            InnerJoin,
            Query::select().expr_as(standard, "standard").take(),
            "enabled",
            Expr::val(true),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(identity)
        .and_where(target.or(listing))
        .take();
    Query::select()
        .columns([
            ("scope", "id"),
            ("scope", "organisation_id"),
            ("scope", "internal"),
            ("scope", "writable"),
            ("scope", "manager"),
            ("scope", "teacher"),
            ("scope", "client"),
            ("scope", "learner"),
            ("scope", "standard"),
            ("scope", "premium"),
            ("scope", "disclosed"),
        ])
        .expr_as(
            Expr::col(("scope", "manager")).or(Expr::col(("scope", "teacher"))),
            "staff",
        )
        .from_subquery(outer, "scope")
        .and_where(
            Expr::col(("scope", "manager")).or(Expr::col(("scope", "teacher"))
                .or(Expr::col(("scope", "client")))
                .or(Expr::col(("scope", "learner")).and(
                    Expr::col(("scope", "premium"))
                        .or(path().ne("/rpc/course_workspace_entitlement")),
                ))),
        )
        .and_where(Expr::col(("scope", "internal")).or(
            Expr::col(("scope", "standard")).or(path().eq("/rpc/course_workspace_entitlement")),
        ))
        .take()
}

pub(super) fn ws_course_base() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "organisation_id"),
            ("a", "internal"),
            ("a", "writable"),
            ("a", "manager"),
            ("a", "teacher"),
            ("a", "client"),
            ("a", "learner"),
            ("a", "standard"),
            ("a", "premium"),
            ("a", "disclosed"),
            ("a", "staff"),
        ])
        .columns([
            ("t", "title"),
            ("t", "description"),
            ("t", "syllabus"),
            ("r", "time_zone"),
        ])
        .expr_as(
            Expr::case(Expr::col(("a", "disclosed")), Expr::col(("r", "venue")))
                .finally(Expr::val(None::<String>)),
            "venue",
        )
        .column(("r", "delivery_type"))
        .expr_as(Expr::col(("o", "name")), "organisation_name")
        .expr_as(
            Expr::case(
                Expr::col(("a", "premium")).and(Expr::exists(
                    Query::select()
                        .expr(one())
                        .from_as(("private", "course_exam_settings"), "e")
                        .and_where(Expr::col(("e", "run_id")).eq(Expr::col(("r", "id"))))
                        .and_where(Expr::col(("e", "required")))
                        .take(),
                )),
                Expr::val(true),
            )
            .finally(Expr::val(false)),
            "exam_required",
        )
        .from_as(("private", "reader_ws_scope"), "a")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).eq(Expr::col(("a", "id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).eq(Expr::col(("r", "template_id"))),
        )
        .join_as(
            LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("a", "disclosed"))
                .and(Expr::col(("o", "id")).eq(Expr::col(("r", "organisation_id")))),
        )
        .take()
}
pub(super) fn ws_course_times() -> SelectStatement {
    Query::select()
        .columns([("s", "starts_at"), ("s", "ends_at")])
        .from_as(("private", "reader_ws_scope"), "c")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).eq(Expr::col(("c", "id"))),
        )
        .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.workspace_run")))
        .take()
}
pub(super) fn ws_catalogue_index() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "title"),
            ("c", "time_zone"),
            ("c", "organisation_name"),
        ])
        .expr_as(
            Expr::SubQuery(
                None,
                Box::new(
                    Query::select()
                        .column(("s", "starts_at"))
                        .from_as(("public", "course_sessions"), "s")
                        .and_where(Expr::col(("s", "course_run_id")).eq(Expr::col(("c", "id"))))
                        .order_by(("s", "starts_at"), sea_query::Order::Asc)
                        .limit(1)
                        .take()
                        .into(),
                ),
            ),
            "starts_at",
        )
        .columns([
            ("c", "premium"),
            ("c", "learner"),
            ("c", "description"),
            ("c", "syllabus"),
            ("c", "venue"),
            ("c", "delivery_type"),
            ("c", "internal"),
        ])
        .from_as(("private", "ws_course_base"), "c")
        .and_where(path().eq("/rpc/my_course_workspaces"))
        .take()
}
pub(super) fn ws_catalogue_teachers() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("c", "id")), "course_id")
        .column(("p", "display_name"))
        .from_as(("private", "ws_catalogue_index"), "c")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "active")).and(Expr::exists(
                Query::select()
                    .expr(one())
                    .from_as(("public", "job_claims"), "claim")
                    .join_as(
                        InnerJoin,
                        ("public", "jobs"),
                        "j",
                        Expr::col(("j", "id")).eq(Expr::col(("claim", "job_id"))),
                    )
                    .and_where(Expr::col(("claim", "lecturer_id")).eq(Expr::col(("p", "id"))))
                    .and_where(Expr::col(("j", "course_run_id")).eq(Expr::col(("c", "id"))))
                    .and_where(Expr::col(("claim", "status")).eq("confirmed"))
                    .and_where(
                        Expr::col(("c", "internal")).or(Expr::exists(
                            Query::select()
                                .expr(one())
                                .from_as(("private", "academy_course_instructors"), "t")
                                .and_where(Expr::col(("t", "course_id")).eq(Expr::col(("c", "id"))))
                                .and_where(
                                    Expr::col(("t", "claim_id")).eq(Expr::col(("claim", "id"))),
                                )
                                .and_where(
                                    Expr::col(("t", "instructor_id")).eq(Expr::col(("p", "id"))),
                                )
                                .and_where(Expr::col(("t", "released_at")).is_null())
                                .take(),
                        )),
                    )
                    .take(),
            )),
        )
        .take()
}
pub(super) fn ws_catalogue_sessions() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("c", "id")), "course_id")
        .columns([("s", "starts_at"), ("s", "ends_at")])
        .from_as(("private", "reader_ws_scope"), "c")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).eq(Expr::col(("c", "id"))),
        )
        .and_where(path().eq("/rpc/my_course_workspaces"))
        .take()
}
pub(super) fn reader_ws_detail() -> SelectStatement {
    Query::select()
        .column(("scope", Asterisk))
        .from_as(("private", "reader_ws_scope"), "scope")
        .and_where(Expr::col("id").eq(setting_uuid("luminovia.workspace_run")))
        .and_where(path().is_in([
            "/rpc/course_workspace",
            "/rpc/course_workspace_action",
            "/rpc/academy_learning_action",
        ]))
        .take()
}

pub(super) fn ws_detail_facts() -> SelectStatement {
    let learner_status = Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(("e", "status"))
                .from_as(("public", "course_enrolments"), "e")
                .and_where(Expr::col(("c", "learner")))
                .and_where(Expr::col(("e", "course_run_id")).eq(Expr::col(("c", "id"))))
                .and_where(Expr::col(("e", "user_id")).eq(uid()))
                .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
                .take()
                .into(),
        ),
    );
    let customer_job = Expr::exists(
        Query::select()
            .expr(one())
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("private", "reader_customer_jobs"),
                "x",
                Expr::col(("x", "id")).eq(Expr::col(("j", "id"))),
            )
            .and_where(Expr::col(("j", "course_run_id")).eq(Expr::col(("c", "id"))))
            .take(),
    );
    let inherited = Expr::col(("c", "disclosed"))
        .and(Expr::col(("c", "manager")).or(Expr::col(("c", "client")).or(customer_job)));
    let no_sessions = Expr::not(exists(
        ("public", "course_sessions"),
        "s",
        Expr::col(("s", "course_run_id")).eq(Expr::col(("c", "id"))),
    ));
    let has_future_session = exists(
        ("public", "course_sessions"),
        "s",
        Expr::col(("s", "course_run_id"))
            .eq(Expr::col(("c", "id")))
            .and(Expr::col(("s", "ends_at")).gte(Expr::from(Func::cust("pg_catalog.now")))),
    );
    let link_allowed = Expr::col(("c", "disclosed"))
        .and(Expr::col(("c", "premium")))
        .and(Expr::col(("r", "delivery_type")).eq("online"))
        .and(no_sessions.or(has_future_session));
    let training_block = Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(("b", "job_id"))
                .from_as(("private", "training_block_imports"), "b")
                .and_where(Expr::col(("b", "course_run_id")).eq(Expr::col(("c", "id"))))
                .and_where(Expr::col(("c", "internal")))
                .and_where(
                    Expr::col(("c", "manager"))
                        .and(grant("jobs.manage"))
                        .or(Expr::col(("c", "teacher")).and(Expr::exists(
                            Query::select()
                                .expr(one())
                                .from_as(("private", "reader_visible_jobs"), "v")
                                .join_as(
                                    InnerJoin,
                                    ("public", "job_claims"),
                                    "j",
                                    Expr::col(("j", "job_id"))
                                        .eq(Expr::col(("v", "id")))
                                        .and(Expr::col(("j", "lecturer_id")).eq(uid()))
                                        .and(Expr::col(("j", "status")).eq("confirmed")),
                                )
                                .and_where(Expr::col(("v", "id")).eq(Expr::col(("b", "job_id"))))
                                .take(),
                        ))),
                )
                .limit(1)
                .take()
                .into(),
        ),
    );
    Query::select()
        .column(("c", "id"))
        .expr_as(learner_status, "learner_status")
        .expr_as(inherited, "inherited")
        .expr_as(Expr::col(("s", "version")), "settings_version")
        .column(("link", "url"))
        .expr_as(Expr::col(("link", "version")), "link_version")
        .column(("link", "company_platform"))
        .expr_as(training_block, "training_block_job_id")
        .expr_as(Expr::col(("es", "version")), "exam_version")
        .column(("t", "visible_from"))
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).eq(Expr::col(("c", "id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_workspace_settings"),
            "s",
            Expr::col(("s", "run_id"))
                .eq(Expr::col(("c", "id")))
                .and(Expr::col(("c", "premium"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_meeting_links"),
            "link",
            Expr::col(("link", "course_run_id"))
                .eq(Expr::col(("c", "id")))
                .and(link_allowed),
        )
        .join_as(
            LeftJoin,
            ("private", "course_exam_settings"),
            "es",
            Expr::col(("es", "run_id"))
                .eq(Expr::col(("c", "id")))
                .and(Expr::col(("c", "premium"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_timed_exams"),
            "t",
            Expr::col(("t", "run_id"))
                .eq(Expr::col(("c", "id")))
                .and(Expr::col(("c", "premium"))),
        )
        .take()
}

pub(super) fn ws_contact_facts() -> SelectStatement {
    let visible = Expr::col(("c", "disclosed")).and(
        Expr::col(("c", "premium"))
            .and(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("p", "id")).eq(Expr::col(("s", "contact_id")))),
            )
            .or(Expr::col(("w", "inherited"))
                .and(Expr::col(("c", "premium")).or(Expr::col(("c", "internal"))))),
    );
    Query::select()
        .columns([("p", "id"), ("p", "name"), ("p", "email"), ("p", "phone")])
        .expr_as(
            Expr::col(("p", "id")).eq(Expr::col(("s", "contact_id"))),
            "selected",
        )
        .expr_as(Expr::col(("o", "archived_at")).is_null(), "active")
        .expr_as(
            Expr::col(("d", "organisation_id")).is_not_null(),
            "configured",
        )
        .expr_as(
            Expr::col(("p", "id")).eq(Expr::col(("d", "contact_id"))),
            "preferred",
        )
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            InnerJoin,
            ("private", "ws_detail_facts"),
            "w",
            Expr::col(("w", "id")).eq(Expr::col(("c", "id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "organisation_contacts"),
            "p",
            Expr::col(("p", "organisation_id"))
                .eq(Expr::col(("c", "organisation_id")))
                .and(Expr::col(("p", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).eq(Expr::col(("p", "organisation_id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_workspace_settings"),
            "s",
            Expr::col(("s", "run_id")).eq(Expr::col(("c", "id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "company_dispatch_settings"),
            "d",
            Expr::col(("d", "organisation_id")).eq(Expr::col(("o", "id"))),
        )
        .and_where(visible)
        .take()
}

pub(super) fn ws_session_facts() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .expr_as(Expr::col(("a", "state")), "attendance")
        .columns([("a", "minutes"), ("a", "version")])
        .expr_as(
            Expr::col(("a", "register_status")),
            "personal_register_status",
        )
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).eq(Expr::col(("c", "id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_attendance"),
            "a",
            Expr::col(("a", "user_id"))
                .eq(uid())
                .and(Expr::col(("a", "session_id")).eq(Expr::col(("s", "id"))))
                .and(Expr::col(("c", "premium")).or(Expr::col(("c", "learner")))),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn workspace_scope_and_detail_retain_route_and_visibility_fences() {
        let scope = reader_ws_scope().to_string(PostgresQueryBuilder);
        let detail = ws_detail_facts().to_string(PostgresQueryBuilder);
        let contacts = ws_contact_facts().to_string(PostgresQueryBuilder);
        let sessions = ws_session_facts().to_string(PostgresQueryBuilder);
        assert!(scope.contains("my_course_workspaces"));
        assert!(scope.contains("reader_customer_runs"));
        assert!(detail.contains("reader_customer_jobs"));
        assert!(detail.contains(r#"AS "learner_status""#));
        assert!(detail.contains(r#"AS "training_block_job_id""#));
        assert!(contacts.contains("company_dispatch_settings"));
        assert!(sessions.contains("course_attendance"));
    }
}
