use super::Projection;
mod activity {
    use crate::commands::{path, uid};
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    fn c(name: &'static str) -> Expr {
        Expr::col(("c", name))
    }

    fn detail_rows(table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .from_as(("private", table), alias)
            .join_as(
                InnerJoin,
                ("private", "reader_ws_detail"),
                "c",
                Expr::col((alias, "run_id")).eq(c("id")),
            )
            .and_where(c("premium"))
            .take()
    }

    pub(super) fn ws_roster() -> SelectStatement {
        let participant = Expr::exists(
            Query::select()
                .expr(1)
                .from(("public", "user_roles"))
                .and_where(Expr::col("user_id").equals(("p", "id")))
                .and_where(Expr::col("role").eq("participant"))
                .take(),
        );
        let member = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_participant_memberships"), "m")
                .and_where(Expr::col(("m", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("m", "organisation_id")).eq(c("organisation_id")))
                .and_where(Expr::col(("m", "status")).eq("active"))
                .take(),
        );
        Query::select()
            .column(("e", "user_id"))
            .expr_as(Expr::col(("p", "display_name")), "name")
            .column(("e", "status"))
            .expr_as(Expr::col(("cr", "id")), "completion_id")
            .from_as(("private", "reader_ws_detail"), "c")
            .join_as(
                InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .eq(c("id"))
                    .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("e", "user_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "course_completion_records"),
                "cr",
                Expr::col(("cr", "run_id"))
                    .eq(c("id"))
                    .and(Expr::col(("cr", "user_id")).equals(("e", "user_id")))
                    .and(Expr::col(("cr", "revoked_at")).is_null()),
            )
            .and_where(c("premium"))
            .and_where(c("staff").or(c("client")))
            .and_where(c("manager").or(Expr::col(("p", "active")).and(participant).and(member)))
            .take()
    }

    pub(super) fn ws_register() -> SelectStatement {
        Query::select()
            .column(("a", "user_id"))
            .expr_as(Expr::col(("s", "id")), "session_id")
            .columns([("a", "state"), ("a", "minutes"), ("a", "version")])
            .from_as(("private", "ws_session_facts"), "s")
            .join_as(
                InnerJoin,
                ("private", "course_attendance"),
                "a",
                Expr::col(("a", "session_id")).equals(("s", "id")),
            )
            .join_as(
                InnerJoin,
                ("private", "ws_roster"),
                "r",
                Expr::col(("r", "user_id")).equals(("a", "user_id")),
            )
            .take()
    }

    pub(super) fn ws_audit() -> SelectStatement {
        let staff = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_ws_detail"))
                .and_where(Expr::col("premium"))
                .and_where(Expr::col("staff"))
                .take(),
        );
        Query::select()
            .columns([
                ("a", "id"),
                ("a", "user_id"),
                ("a", "session_id"),
                ("a", "reason"),
                ("a", "old_state"),
                ("a", "new_state"),
                ("a", "created_at"),
            ])
            .from_as(("private", "course_attendance_audit"), "a")
            .join_as(
                InnerJoin,
                ("private", "ws_session_facts"),
                "s",
                Expr::col(("s", "id")).equals(("a", "session_id")),
            )
            .and_where(staff)
            .take()
    }

    pub(super) fn ws_preparation() -> SelectStatement {
        detail_rows("course_preparation_items", "i")
            .columns([
                ("i", "id"),
                ("i", "label"),
                ("i", "done"),
                ("i", "client_visible"),
                ("i", "version"),
            ])
            .and_where(c("staff").or(c("client").and(Expr::col(("i", "client_visible")))))
            .take()
    }

    pub(super) fn ws_questions() -> SelectStatement {
        detail_rows("course_questions", "q")
            .columns([
                ("q", "id"),
                ("q", "body"),
                ("q", "answer"),
                ("q", "version"),
            ])
            .expr_as(Expr::col(("q", "author_id")).eq(uid()), "mine")
            .column(("q", "created_at"))
            .and_where(c("staff").or(c("learner")))
            .take()
    }

    pub(super) fn ws_notebook() -> SelectStatement {
        detail_rows("course_notebooks", "n")
            .columns([("n", "body"), ("n", "version")])
            .and_where(Expr::col(("n", "user_id")).eq(uid()))
            .take()
    }

    pub(super) fn ws_feedback() -> SelectStatement {
        detail_rows("course_feedback", "f")
            .columns([("f", "rating"), ("f", "comment"), ("f", "version")])
            .and_where(Expr::col(("f", "user_id")).eq(uid()))
            .take()
    }

    pub(super) fn ws_feedback_facts() -> SelectStatement {
        let sufficient = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "course_feedback"), "x")
                .and_where(Expr::col(("x", "run_id")).eq(c("id")))
                .offset(2)
                .limit(1)
                .take(),
        );
        let responses = Query::select()
            .columns([("f", "rating"), ("f", "comment")])
            .and_where(sufficient)
            .take();
        detail_rows("course_feedback", "f")
            .columns([("visible", "rating"), ("visible", "comment")])
            .join_lateral(LeftJoin, responses, "visible", Expr::val(true))
            .and_where(c("staff").or(c("client")))
            .and_where(path().eq("/rpc/course_workspace"))
            .take()
    }

    pub(super) fn ws_completion() -> SelectStatement {
        detail_rows("course_completion_records", "x")
            .columns([("x", "id"), ("x", "created_at")])
            .and_where(Expr::col(("x", "user_id")).eq(uid()))
            .and_where(Expr::col(("x", "revoked_at")).is_null())
            .take()
    }

    pub(super) fn ws_repeat_candidates() -> SelectStatement {
        Query::select()
            .columns([("x", "id"), ("x", "created_at")])
            .expr_as(
                Expr::col(("x", "payload")).binary(PgBinOper::GetJsonField, "sessions"),
                "sessions",
            )
            .from_as(("private", "client_course_requests"), "x")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("x", "job_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "reader_ws_detail"),
                "c",
                Expr::col(("j", "course_run_id"))
                    .eq(c("id"))
                    .and(c("organisation_id").equals(("x", "organisation_id"))),
            )
            .and_where(c("premium"))
            .and_where(c("internal"))
            .and_where(c("client"))
            .take()
    }

    #[test]
    fn feedback_rows_keep_the_privacy_floor() {
        let sql = ws_feedback_facts().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains("LEFT JOIN LATERAL"));
        assert!(sql.contains("LIMIT 1 OFFSET 2"));
    }
}
#[path = "workspace/detail.rs"]
mod detail;
mod files {
    use crate::commands::uid;
    use sea_query::{
        BinOper, Expr, ExprTrait, Func,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };
    fn x(name: &'static str) -> Expr {
        Expr::col(("x", name))
    }
    fn f(name: &'static str) -> Expr {
        Expr::col(("f", name))
    }
    fn c(name: &'static str) -> Expr {
        Expr::col(("c", name))
    }
    fn d(name: &'static str) -> Expr {
        Expr::col(("d", name))
    }
    fn v(name: &'static str) -> Expr {
        Expr::col(("v", name))
    }
    fn referenced(table: &'static str, field: &'static str, value: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", table))
                .and_where(Expr::col(field).eq(value))
                .take(),
        )
    }
    fn ordinary_version() -> Expr {
        referenced("course_attendance_evidence", "version_id", v("id"))
            .not()
            .and(referenced("course_exam_documents", "version_id", v("id")).not())
    }

    pub(super) fn reader_ws_files() -> SelectStatement {
        let acknowledged = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "course_resource_acknowledgements"), "a")
                .and_where(Expr::col(("a", "resource_id")).eq(x("id")))
                .and_where(Expr::col(("a", "user_id")).eq(uid()))
                .take(),
        );
        let permitted = c("staff")
            .or(x("audience").eq("all"))
            .or(c("client").and(x("audience").eq("client")))
            .or(c("learner").and(x("audience").eq("participants")));
        let own_material = c("teacher")
            .and(x("created_by").eq(uid()))
            .and(d("scope").eq("personal"))
            .and(d("kind").eq("material"))
            .and(d("owner_id").eq(uid()))
            .and(d("uploaded_by").eq(uid()))
            .and(v("uploaded_by").eq(uid()));
        let academy_owner = x("created_by").eq(uid()).and(
            c("manager")
                .or(c("client").and(x("ownership_kind").eq("company")))
                .or(c("teacher").and(x("ownership_kind").eq("lecturer"))),
        );
        let deletion_scope = Expr::exists(
            Query::select()
                .expr(1)
                .from_function(
                    Func::cust("pg_catalog.jsonb_array_elements").arg(Expr::col(("op", "scope"))),
                    "e",
                )
                .and_where(
                    Expr::col("e")
                        .binary(PgBinOper::CastJsonField, "table")
                        .eq("private.course_resources"),
                )
                .take(),
        );
        let removal = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "deletion_operations"), "op")
                .and_where(Expr::col(("op", "status")).ne("completed"))
                .and_where(
                    Expr::col(("op", "target_id"))
                        .is_in([
                            x("id"),
                            v("id"),
                            c("id"),
                            d("id"),
                            d("owner_id"),
                            d("uploaded_by"),
                            c("organisation_id"),
                            x("created_by"),
                        ])
                        .or(deletion_scope),
                )
                .take(),
        );
        Query::select()
            .columns([
                ("x", "id"),
                ("x", "run_id"),
                ("x", "ownership_kind"),
                ("x", "category"),
                ("x", "audience"),
                ("x", "created_at"),
            ])
            .expr_as(v("id"), "version_id")
            .expr_as(v("original_name"), "name")
            .columns([("v", "version"), ("v", "sha256")])
            .expr_as(acknowledged, "acknowledged")
            .expr_as(
                referenced("course_attendance_evidence", "resource_id", x("id")),
                "evidence",
            )
            .columns([
                ("c", "internal"),
                ("c", "client"),
                ("c", "manager"),
                ("c", "premium"),
                ("c", "standard"),
                ("d", "unfenced"),
            ])
            .expr_as(permitted, "permitted")
            .expr_as(own_material, "own_material")
            .expr_as(academy_owner, "academy_owner")
            .expr_as(
                d("kind").eq("material").and(ordinary_version()),
                "standard_file",
            )
            .from_as(("private", "reader_ws_detail"), "c")
            .join_as(
                InnerJoin,
                ("private", "course_resources"),
                "x",
                x("run_id").eq(c("id")).and(x("removed_at").is_null()),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                v("id").eq(x("version_id")).and(v("status").eq("clean")),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                d("id").eq(v("document_id")).and(d("deleted_at").is_null()),
            )
            .and_where(c("standard"))
            .and_where(removal.not())
            .take()
    }

    pub(super) fn ws_files() -> SelectStatement {
        let version = Query::select()
            .columns([("f", "version_id"), ("f", "sha256")])
            .and_where(f("permitted"))
            .take();
        let removable = f("sha256").is_not_null().and(f("unfenced"));
        let hidden_company = f("internal")
            .and(f("client"))
            .and(f("ownership_kind").eq("company"))
            .and(f("audience").is_in(["staff", "participants"]))
            .and(
                f("category")
                    .eq("material")
                    .or(f("category").eq("report").and(f("premium"))),
            )
            .and(f("standard_file"))
            .and(f("evidence").not())
            .and(removable.clone());
        let manage = Expr::col(("h", "manage"));
        let can_remove = f("evidence").not().and(
            f("internal")
                .binary(BinOper::Custom("IS"), false)
                .and(f("academy_owner"))
                .or(f("internal").binary(BinOper::Custom("IS NOT"), false).and(
                    f("manager")
                        .or(f("own_material"))
                        .or(manage.clone())
                        .or(f("client")
                            .and(f("audience").is_in(["client", "all"]))
                            .and(removable)),
                )),
        );
        Query::select()
            .columns([
                ("f", "id"),
                ("f", "name"),
                ("visible", "version_id"),
                ("f", "version"),
                ("visible", "sha256"),
                ("f", "ownership_kind"),
                ("f", "category"),
                ("f", "audience"),
            ])
            .expr_as(f("permitted").and(f("acknowledged")), "acknowledged")
            .column(("f", "created_at"))
            .expr_as(f("permitted").not(), "hidden")
            .expr_as(can_remove, "can_remove")
            .from_as(("private", "reader_ws_files"), "f")
            .join_lateral(LeftJoin, version, "visible", Expr::val(true))
            .join_lateral(
                InnerJoin,
                Query::select().expr_as(hidden_company, "manage").take(),
                "h",
                Expr::val(true),
            )
            .and_where(
                f("permitted")
                    .and(f("premium").or(f("category").eq("material").and(f("standard_file"))))
                    .or(manage),
            )
            .take()
    }

    fn run_job() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "jobs"), "j")
                .and_where(Expr::col(("j", "id")).equals(("doc", "job_id")))
                .and_where(Expr::col(("j", "course_run_id")).eq(c("id")))
                .take(),
        )
    }
    fn own_document(alias: &'static str) -> Expr {
        Expr::col((alias, "scope"))
            .eq("personal")
            .and(Expr::col((alias, "owner_id")).eq(uid()))
    }
    fn live_material() -> Expr {
        d("kind")
            .eq("material")
            .and(d("deleted_at").is_null())
            .and(v("status").eq("clean"))
    }

    pub(super) fn ws_share() -> SelectStatement {
        let installed = Expr::from(
            Query::select()
                .expr(Expr::col("edition").ne("internal").or(Expr::col("enabled")))
                .from(("private", "reader_installation"))
                .take(),
        );
        Query::select()
            .column(("v", "id"))
            .expr_as(v("original_name"), "name")
            .column(("v", "version"))
            .from_as(("private", "reader_ws_detail"), "c")
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "doc",
                own_document("doc").or(run_job()),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                d("id").equals(("doc", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                v("document_id").eq(d("id")),
            )
            .and_where(c("manager"))
            .and_where(live_material())
            .and_where(c("premium").or(installed.and(d("unfenced")).and(ordinary_version())))
            .take()
    }

    pub(super) fn ws_share_source() -> SelectStatement {
        Query::select()
            .column(("v", "id"))
            .expr_as(d("id"), "document_id")
            .from_as(("private", "ws_writer"), "c")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                v("id").eq(c("version_key")),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                d("id").eq(v("document_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "doc",
                Expr::col(("doc", "id")).eq(d("id")),
            )
            .and_where(c("staff").or(c("client")))
            .and_where(c("operation").eq("resource_share"))
            .and_where(live_material())
            .and_where(v("sha256").is_not_null())
            .and_where(own_document("d").or(c("manager").and(run_job())))
            .and_where(c("premium").or(ordinary_version()))
            .take()
    }

    #[test]
    fn management_does_not_expose_hidden_file_digest() {
        let sql = ws_files().to_string(sea_query::PostgresQueryBuilder);
        assert!(
            sql.contains(
                r#"LATERAL (SELECT "f"."version_id", "f"."sha256" WHERE "f"."permitted")"#
            )
        );
        assert!(sql.contains(r#""f"."internal" IS NOT FALSE"#));
    }
}
#[path = "workspace/scope.rs"]
mod scope;
#[path = "workspace/write.rs"]
mod write;

pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_ws_scope", scope::reader_ws_scope()),
    built_view!("ws_course_base", scope::ws_course_base()),
    built_view!("ws_course_times", scope::ws_course_times()),
    built_view!("ws_catalogue_index", scope::ws_catalogue_index()),
    built_view!("ws_catalogue_teachers", scope::ws_catalogue_teachers()),
    built_view!("ws_catalogue_sessions", scope::ws_catalogue_sessions()),
    built_view!("reader_ws_detail", scope::reader_ws_detail()),
    built_view!("ws_detail_facts", scope::ws_detail_facts()),
    built_view!("ws_contact_facts", scope::ws_contact_facts()),
    built_view!("ws_session_facts", scope::ws_session_facts()),
    built_view!("ws_roster", activity::ws_roster()),
    built_view!("ws_register", activity::ws_register()),
    built_view!("ws_audit", activity::ws_audit()),
    built_view!("ws_preparation", activity::ws_preparation()),
    built_view!("ws_questions", activity::ws_questions()),
    built_view!("ws_notebook", activity::ws_notebook()),
    built_view!("ws_feedback", activity::ws_feedback()),
    built_view!("ws_feedback_facts", activity::ws_feedback_facts()),
    built_view!("ws_completion", activity::ws_completion()),
    built_view!("ws_repeat_candidates", activity::ws_repeat_candidates()),
    built_view!("reader_ws_files", files::reader_ws_files()),
    built_view!("ws_files", files::ws_files()),
    built_view!("ws_share", files::ws_share()),
    built_view!("ws_exam_revisions", detail::ws_exam_revisions()),
    built_view!("ws_exam_window", detail::ws_exam_window()),
    built_view!("ws_exam_files", ws_exam_files()),
    built_view!("reader_ws_quiz", detail::reader_ws_quiz()),
    built_view!("ws_pending_draws", detail::ws_pending_draws()),
    built_view!("ws_quiz_settings", detail::ws_quiz_settings()),
    built_view!("ws_quiz_attempt_facts", detail::ws_quiz_attempt_facts()),
    built_view!("ws_draft", detail::ws_draft()),
    built_view!("ws_prompt_facts_v2", detail::ws_prompt_facts_v2()),
    built_view!("ws_writer", detail::ws_writer()),
    built_view!("ws_share_source", files::ws_share_source()),
    built_view!("ws_scoring", detail::ws_scoring()),
    built_view!("ws_grade_attempts", detail::ws_grade_attempts()),
];

fn ws_exam_files() -> sea_query::SelectStatement {
    use crate::commands::{setting, uid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query};

    let now = || Expr::from(Func::cust("pg_catalog.statement_timestamp"));
    let end = Expr::from(
        Func::cust("NULLIF")
            .arg(setting("luminovia.exam_window_end"))
            .arg(""),
    )
    .cast_as("timestamptz");
    let permitted = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "ws_exam_window"), "win")
            .and_where(Expr::col(("win", "id")).equals(("c", "id")))
            .and_where(Expr::col(("win", "actor")).eq(uid()))
            .and_where(Expr::col(("win", "version")).equals(("t", "version")))
            .and_where(
                Expr::col("win")
                    .cast_as("text")
                    .eq(setting("luminovia.exam_window_key")),
            )
            .and_where(now().lt(end.clone()))
            .take(),
    );
    let time = Expr::col(("t", "run_id"))
        .is_null()
        .or(Expr::col(("t", "published_at"))
            .is_null()
            .and(now().gte(Expr::col(("t", "starts_at"))))
            .and(now().lt(Expr::col(("t", "ends_at"))).or(permitted)));
    let newer = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "newer")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_exam_documents"),
                "x",
                Expr::col(("x", "version_id")).equals(("newer", "id")),
            )
            .and_where(Expr::col(("newer", "document_id")).equals(("d", "id")))
            .and_where(Expr::col(("newer", "version")).gt(Expr::col(("v", "version"))))
            .and_where(Expr::col(("x", "run_id")).equals(("c", "id")))
            .and_where(Expr::col(("x", "audience")).eq("students"))
            .take(),
    );

    let staff = Expr::col(("c", "staff"));
    let actor = staff.clone().or(Expr::col(("c", "client")));
    let remove = actor
        .clone()
        .and(Expr::col(("c", "writable")))
        .and(Expr::col(("e", "created_by")).eq(uid()))
        .and(Expr::col(("d", "owner_id")).eq(uid()));
    Query::select()
        .column(("e", "id"))
        .expr_as(Expr::col(("v", "original_name")), "name")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns([("v", "version"), ("e", "audience"), ("e", "created_at")])
        .expr_as(Func::coalesce([remove, Expr::val(false)]), "can_remove")
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_exam_documents"),
            "e",
            Expr::col(("e", "run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("e", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("e", "version_id"))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "sha256")).is_not_null())
                .and(Expr::col(("v", "mime_type")).eq("application/pdf")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_exam_settings"),
            "settings",
            Expr::col(("settings", "run_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_timed_exams"),
            "t",
            Expr::col(("t", "run_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "premium")))
        .and_where(Expr::col(("e", "audience")).eq("students").or(staff))
        .and_where(
            actor.or(Expr::col(("settings", "required"))
                .and(time)
                .and(newer.not())),
        )
        .and_where(Expr::col(("c", "internal")).or(workspace_exam_external()))
        .take()
}
fn workspace_exam_external() -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, extension::postgres::PgBinOper};
    let document_link = |table, filter| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "u",
                    Expr::col(("u", "id")).equals(("x", "version_id")),
                )
                .and_where(Expr::col(("u", "document_id")).equals(("d", "id")))
                .and_where(filter)
                .take(),
        )
    };
    let direct = |table| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .and_where(Expr::col(("x", "document_id")).equals(("d", "id")))
                .take(),
        )
    };
    let version_staff = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "x")
            .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
            .and_where(Expr::col(("x", "audience")).eq("exam_staff"))
            .take(),
    );
    let wrong = |field| {
        Expr::col(("x", field))
            .ne("exam_staff")
            .or(Expr::col(("x", "run_id")).ne(Expr::col(("c", "id"))))
    };
    let student = Expr::col(("e", "audience"))
        .eq("students")
        .and(Expr::col(("settings", "required")))
        .and(version_staff.not());
    let staff = Expr::col(("e", "audience"))
        .eq("exam_staff")
        .and(Expr::col(("d", "kind")).eq("material"))
        .and(document_link("academy_course_material_intake", wrong("purpose")).not())
        .and(document_link("course_resources", Expr::col(("x", "removed_at")).is_null()).not())
        .and(document_link("course_exam_documents", wrong("audience")).not());
    Expr::col(("v", "sha256"))
        .binary(PgBinOper::Regex, "^[0-9a-f]{64}$")
        .and(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(Func::cust("pg_catalog.btrim").arg(Expr::col(("v", "scanner_version"))))
                    .arg(""),
            )
            .is_not_null(),
        )
        .and(crate::file_receipts::unfenced())
        .and(direct("support_attachments").not())
        .and(direct("accounting_customer_invoices").not())
        .and(direct("accounting_customer_credit_notes").not())
        .and(student.or(staff))
}
