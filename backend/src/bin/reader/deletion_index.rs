//! No mutation, scope predicates or deletion plans are granted to the reader.
//! reader_deletion_* are private intermediates for the three scoped outputs.
use super::{
    Projection,
    commands::{optional_setting, path, uid},
    reader_scope::{any_role, grant, role},
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
mod courses {
    //! Draft course deletion candidates, with every retained use rechecked.
    use crate::commands::setting_uuid;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType};

    use super::exists;
    fn run_use(schema: &'static str, table: &'static str, column: &'static str) -> Expr {
        exists(
            (schema, table),
            "u",
            Expr::col(("u", column)).equals(("r", "id")),
        )
    }

    fn run_candidates() -> SelectStatement {
        let active_installation = exists(
            ("private", "installation_identity"),
            "ii",
            Expr::col(("ii", "edition")).eq("internal"),
        );
        let mut retained = run_use("public", "course_enrolments", "course_run_id");
        let retained_checks = [
            run_use("public", "course_reviews", "course_run_id"),
            run_use("private", "course_completion_records", "run_id"),
            run_use("private", "course_evaluations", "run_id"),
            run_use("private", "course_feedback", "run_id"),
            run_use("private", "course_submissions", "run_id"),
            run_use("private", "course_resources", "run_id"),
            run_use("private", "course_exam_documents", "run_id"),
            run_use("private", "course_timed_exams", "run_id"),
            run_use("private", "course_text_exam_versions", "run_id"),
            run_use("private", "course_assignments", "run_id"),
            run_use("private", "course_quizzes", "run_id"),
            run_use("private", "course_h5p_packages", "run_id"),
            run_use("private", "course_scorm_packages", "run_id"),
            run_use("private", "lti_course_registrations", "run_id"),
            run_use("private", "course_content_drafts", "course_run_id"),
            run_use("private", "course_content_revisions", "course_run_id"),
            run_use("private", "course_welcome_revisions", "course_run_id"),
            run_use("private", "training_course_delivery", "course_run_id"),
        ];
        for check in retained_checks {
            retained = retained.or(check);
        }
        let participant_room = exists(
            ("public", "chat_rooms"),
            "u",
            Expr::col(("u", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("u", "kind")).eq("participant_course")),
        );
        let assigned_class = run_use("private", "course_class_assignments", "course_id");
        let related_program = exists(
            ("private", "learning_program_courses"),
            "u",
            Expr::col(("u", "course_id"))
                .equals(("r", "id"))
                .or(Expr::col(("u", "curriculum_course_id")).equals(("r", "id"))),
        );
        let past_session = exists(
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")).and(
                Expr::col(("s", "starts_at")).lte(Func::cust("pg_catalog.statement_timestamp")),
            ),
        );
        let session_attendance = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "course_sessions"), "s")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_attendance"),
                    "a",
                    Expr::col(("a", "session_id")).equals(("s", "id")),
                )
                .and_where(Expr::col(("s", "course_run_id")).equals(("r", "id")))
                .take(),
        );
        let meeting = exists(
            ("private", "course_meeting_links"),
            "u",
            Expr::col(("u", "course_run_id")).equals(("r", "id")).and(
                Expr::col(("u", "url"))
                    .ne("")
                    .or(Expr::col(("u", "company_platform"))),
            ),
        );
        let blocking = participant_room
            .or(assigned_class)
            .or(related_program)
            .or(session_attendance)
            .or(meeting);
        Query::select()
            .column(("r", "id"))
            .column(("r", "organisation_id"))
            .expr_as(Expr::val("course_run"), "kind")
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .and_where(Expr::col(("r", "organisation_id")).is_not_null())
            .and_where(Expr::col(("r", "creation_origin")).eq("company"))
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(Expr::col(("r", "published")).eq(false))
            .and_where(Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("t", "building_block_id")).is_null())
            .and_where(Expr::col(("t", "building_block_source_id")).is_null())
            .and_where(active_installation)
            .and_where(run_use("public", "jobs", "course_run_id").not())
            .and_where(run_use("private", "course_readiness_settings", "course_run_id").not())
            .and_where(run_use("private", "course_readiness_tasks", "course_run_id").not())
            .and_where(run_use("private", "course_preparation_items", "run_id").not())
            .and_where(run_use("private", "course_workspace_settings", "run_id").not())
            .and_where(past_session.not())
            .and_where(retained.or(blocking).not())
            .take()
    }

    fn template_candidates() -> SelectStatement {
        Query::select()
            .column(("t", "id"))
            .expr_as(Expr::col(("t", "owner_organisation_id")), "organisation_id")
            .expr_as(Expr::val("course_template"), "kind")
            .from_as(("public", "course_templates"), "t")
            .and_where(Expr::col(("t", "owner_organisation_id")).is_not_null())
            .and_where(Expr::col(("t", "building_block_id")).is_null())
            .and_where(Expr::col(("t", "building_block_source_id")).is_null())
            .and_where(
                exists(
                    ("public", "course_runs"),
                    "r",
                    Expr::col(("r", "template_id")).equals(("t", "id")),
                )
                .not(),
            )
            .take()
    }

    fn operation_gate() -> Expr {
        exists(
            ("private", "deletion_operations"),
            "op",
            Expr::col(("op", "target_id"))
                .equals(("d", "id"))
                .and(Expr::col(("op", "kind")).equals(("d", "kind")))
                .and(Expr::col(("op", "authority")).eq("company"))
                .and(Expr::col(("op", "applied")).not())
                .and(Expr::col(("op", "status")).ne("completed"))
                .and(
                    Expr::col(("a", "route"))
                        .eq("/rpc/deletion_operations")
                        .or(Expr::col(("op", "id"))
                            .eq(setting_uuid("luminovia.deletion_status_id"))),
                )
                .and(
                    Expr::col(("op", "actor_id"))
                        .equals(("a", "id"))
                        .or(Expr::col(("a", "manager"))),
                ),
        )
    }

    pub(super) fn rows() -> SelectStatement {
        let candidates = run_candidates()
            .union(UnionType::All, template_candidates())
            .take();
        let route = || Expr::col(("a", "route"));
        let client = || Expr::col(("a", "client"));
        let membership = Expr::col(("d", "organisation_id")).in_subquery(
            Query::select()
                .column("organisation_id")
                .from(("private", "dashboard_memberships"))
                .take(),
        );
        let by_resource = route()
            .eq("/rpc/deletion_resources")
            .and(Expr::col(("a", "kind")).equals(("d", "kind")))
            .and(client())
            .and(membership);
        let by_operation = route()
            .is_in(["/rpc/deletion_operations", "/rpc/deletion_status"])
            .and(Expr::col(("a", "manager")).or(client()))
            .and(operation_gate());
        Query::select()
            .columns([("d", "id"), ("d", "organisation_id"), ("d", "kind")])
            .from_as(("private", "deletion_index_actor"), "a")
            .join_lateral(JoinType::InnerJoin, candidates, "d", Expr::val(true))
            .and_where(by_resource.or(by_operation))
            .take()
    }

    #[test]
    fn course_deletion_rows_keep_draft_fences_and_typed_pairing() {
        use sea_query::PostgresQueryBuilder;
        let sql = rows().to_string(PostgresQueryBuilder);
        for table in [
            "course_runs",
            "course_templates",
            "course_enrolments",
            "course_attendance",
            "course_readiness_tasks",
            "learning_program_courses",
        ] {
            assert!(sql.contains(table), "missing {table}");
        }
        assert!(sql.contains("deletion_index_actor"));
        assert!(sql.contains("course_run"));
        assert!(sql.contains("course_template"));
    }
}
mod operations {
    //! Recheck each operation independently of the resource list. Once
    //! applied, a removed room or company course may no longer be queryable.
    //! Neither selectors nor authorization context leave this view.
    use crate::commands::{distinct, setting_uuid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

    use super::{any_role, exists};
    fn json_text(alias: &'static str, key: &'static str) -> Expr {
        Expr::col((alias, "authorization_context")).binary(PgBinOper::CastJsonField, key)
    }
    pub(super) fn rows() -> SelectStatement {
        let scope_invoice = Expr::exists(
            Query::select()
                .expr(1)
                .from_function(
                    Func::cust("pg_catalog.jsonb_array_elements").arg(Expr::col(("o", "scope"))),
                    "e",
                )
                .and_where(
                    Expr::col("e")
                        .binary(PgBinOper::CastJsonField, "table")
                        .eq("public.invoices"),
                )
                .take(),
        );
        let scope_ok =
            Expr::from(Func::cust("pg_catalog.jsonb_typeof").arg(Expr::col(("o", "scope"))))
                .eq("array")
                .and(Expr::not(scope_invoice));
        let company_course = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_deletion_courses"), "d")
                .and_where(Expr::col(("d", "id")).eq(Expr::col(("o", "target_id"))))
                .and_where(Expr::col(("d", "kind")).eq(Expr::col(("o", "kind"))))
                .and_where(
                    Expr::col(("d", "organisation_id")).eq(Expr::col(("o", "organisation_id"))),
                )
                .take(),
        );
        let dashboard_company = Expr::col(("o", "organisation_id")).in_subquery(
            Query::select()
                .column("organisation_id")
                .from(("private", "dashboard_memberships"))
                .take(),
        );
        let owns_job = exists(
            ("private", "reader_job_owners"),
            "w",
            Expr::col(("w", "job_id"))
                .eq(Expr::col(("o", "target_id")))
                .and(Expr::col(("w", "organisation_id")).eq(Expr::col(("o", "organisation_id")))),
        );
        let job_exists = exists(
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).eq(Expr::col(("o", "target_id"))),
        );
        let permission = json_text("o", "permission");
        let room_id = json_text("o", "room_id");
        let room_kind = json_text("o", "room_kind");
        let permission_ok = permission.clone().is_null().or(exists(
            ("private", "reader_grants"),
            "g",
            Expr::col(("g", "permission")).eq(permission),
        ));
        let contracts_ok = distinct(json_text("o", "read_contracts"), Expr::val("true"))
            .or(Expr::col(("a", "read_contracts")));
        let room_membership = exists(
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "user_id"))
                .eq(Expr::col(("a", "id")))
                .and(Expr::col(("m", "removed_at")).is_null())
                .and(
                    Expr::col(("m", "room_id"))
                        .cast_as("text")
                        .eq(room_id.clone()),
                ),
        );
        let room_id_ok = room_id.clone().is_null().or(Expr::col(("o", "kind"))
            .eq("chat_room")
            .and(Expr::col(("o", "applied")))
            .or(room_membership));
        let general_role_ok = distinct(room_kind.clone(), Expr::val("general")).or(any_role(&[
            "owner",
            "admin",
            "lecturer",
            "senior_lecturer",
        ]));
        let topic_role_ok = room_kind
            .clone()
            .is_null()
            .or(room_kind.clone().is_not_in(["topic", "lecturer_course"]))
            .or(any_role(&[
                "owner",
                "admin",
                "management",
                "lecturer",
                "senior_lecturer",
            ]));
        let chat_room_ok = room_id
            .clone()
            .eq(Expr::col(("o", "target_id")).cast_as("text"))
            .and(
                Expr::col(("o", "applied"))
                    .or(json_text("o", "requires_owner")
                        .eq("false")
                        .and(Expr::col(("a", "courses"))))
                    .or(exists(
                        ("public", "chat_rooms"),
                        "r",
                        Expr::col(("r", "id"))
                            .eq(Expr::col(("o", "target_id")))
                            .and(Expr::col(("r", "owner_id")).eq(Expr::col(("a", "id")))),
                    )),
            );
        let message_ok = room_id.clone().is_not_null().and(
            json_text("o", "is_author").eq("true").or(exists(
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id"))
                    .cast_as("text")
                    .eq(room_id)
                    .and(Expr::col(("r", "kind")).ne("dm"))
                    .and(
                        Expr::col(("r", "owner_id"))
                            .eq(Expr::col(("a", "id")))
                            .or(Expr::col(("a", "moderate"))),
                    ),
            )),
        );
        let scoped_kind = Expr::case(
            Expr::col(("o", "kind")).eq("organisation_contact"),
            Expr::col(("a", "companies")),
        )
        .case(
            Expr::col(("o", "kind")).is_in(["course_run", "course_template"]),
            Expr::col(("a", "courses")),
        )
        .case(
            Expr::col(("o", "kind")).eq("contract"),
            Expr::col(("a", "contracts")),
        )
        .case(
            Expr::col(("o", "kind")).is_in(["invoice", "payment"]),
            Expr::col(("a", "finance")),
        )
        .case(Expr::col(("o", "kind")).eq("chat_room"), chat_room_ok)
        .case(Expr::col(("o", "kind")).eq("message"), message_ok)
        .finally(false);
        let scoped = Expr::from(
            Func::cust("pg_catalog.jsonb_typeof").arg(Expr::col(("o", "authorization_context"))),
        )
        .eq("object")
        .and(permission_ok)
        .and(contracts_ok)
        .and(room_id_ok)
        .and(general_role_ok)
        .and(topic_role_ok)
        .and(scoped_kind);
        let company = Expr::col(("o", "kind"))
            .is_in(["job", "course_run", "course_template"])
            .and(dashboard_company)
            .and(
                Expr::col(("o", "applied"))
                    .or(Expr::col(("o", "kind")).ne("job"))
                    .or(Expr::not(job_exists))
                    .or(owns_job),
            );
        let authority = Expr::case(
            Expr::col(("o", "actor_id")).ne(Expr::col(("a", "id"))),
            Expr::col(("o", "authority"))
                .is_in(["admin", "company"])
                .and(Expr::col(("a", "manager"))),
        )
        .case(
            Expr::col(("o", "authority")).eq("admin"),
            Expr::col(("a", "manager")).or(Expr::col(("o", "kind")).eq("account")),
        )
        .case(Expr::col(("o", "authority")).eq("owner"), true)
        .case(Expr::col(("o", "authority")).eq("company"), company)
        .case(Expr::col(("o", "authority")).eq("scoped"), scoped)
        .finally(false);
        let account_target =
            Expr::col(("o", "kind"))
                .ne("account")
                .or(Expr::col(("o", "authority"))
                    .eq("admin")
                    .and(Expr::col(("a", "roles")))
                    .and(Expr::col(("o", "target_id")).ne(Expr::col(("a", "id"))))
                    .and(
                        Expr::col(("a", "authority_rank"))
                            .gt(Expr::col(("o", "target_rank")))
                            .or(Expr::col(("a", "authority_rank"))
                                .eq(3)
                                .and(Expr::col(("o", "target_rank")).eq(3))),
                    ));
        let authority_scoped =
            Expr::col(("o", "authority"))
                .ne("company")
                .or(Expr::col(("o", "applied"))
                    .or(Expr::col(("o", "kind")).is_not_in(["course_run", "course_template"]))
                    .or(company_course));
        Query::select()
            .columns([
                ("o", "id"),
                ("o", "status"),
                ("o", "kind"),
                ("o", "target_id"),
                ("o", "created_at"),
            ])
            .from_as(("private", "deletion_operations"), "o")
            .join_as(
                InnerJoin,
                ("private", "deletion_index_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "route"))
                    .eq("/rpc/deletion_operations")
                    .and(Expr::col(("o", "status")).ne("completed"))
                    .or(Expr::col(("a", "route")).eq("/rpc/deletion_status").and(
                        Expr::col(("o", "id")).eq(setting_uuid("luminovia.deletion_status_id")),
                    )),
            )
            .and_where(Expr::col(("o", "actor_id")).is_not_null())
            .and_where(Expr::col(("o", "target_id")).is_not_null())
            .and_where(
                Expr::col(("o", "kind"))
                    .is_not_in(["job", "course_run"])
                    .or(Expr::col(("a", "finance")).or(scope_ok)),
            )
            .and_where(authority_scoped)
            .and_where(account_target)
            .and_where(authority.into())
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;
        #[test]
        fn operation_index_keeps_authority_and_context_fences() {
            let sql = rows().to_string(PostgresQueryBuilder);
            assert!(sql.contains("authorization_context"));
            assert!(sql.contains("dashboard_memberships"));
            assert!(sql.contains("deletion_status_id"));
            assert!(sql.contains("reader_deletion_courses"));
        }
    }
}
mod resources {
    //! Registry keys select fixed relations. Subject restrictions come before
    //! the administrative fallback, including for chats and personal records.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    fn selected(
        id: Expr,
        label: Expr,
        table: (&'static str, &'static str),
        alias: &'static str,
        filter: Expr,
    ) -> SelectStatement {
        Query::select()
            .expr_as(id, "id")
            .expr_as(label, "label")
            .from_as(table, alias)
            .and_where(filter)
            .take()
    }
    fn no_label() -> Expr {
        Expr::val(Option::<String>::None)
    }
    fn rank_profile() -> SelectStatement {
        let privileged = Expr::col(("u", "role"))
            .is_in(["management", "admin"])
            .or(Expr::col(("a", "authority_rank"))
                .eq(1)
                .and(Expr::col(("u", "role")).is_in([
                    "client",
                    "participant",
                    "guest",
                    "lecturer",
                    "senior_lecturer",
                ])));
        let restricted = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(privileged)
                .take(),
        );
        let allowed =
            Expr::col(("a", "authority_rank"))
                .eq(3)
                .or(Expr::col(("a", "authority_rank"))
                    .gt(0)
                    .and(restricted.not()));
        selected(
            Expr::col(("p", "id")),
            Expr::col(("p", "display_name")).cast_as("text"),
            ("public", "profiles"),
            "p",
            Expr::col(("a", "kind")).eq("account").and(
                Expr::col(("a", "roles"))
                    .and(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
                    .and(allowed),
            ),
        )
    }
    fn plain(
        schema: &'static str,
        table: &'static str,
        alias: &'static str,
        id: &'static str,
        kind: &'static str,
    ) -> SelectStatement {
        selected(
            Expr::col((alias, id)),
            no_label(),
            (schema, table),
            alias,
            Expr::col(("a", "kind")).eq(kind),
        )
    }
    fn resources() -> SelectStatement {
        let profiles = rank_profile();
        let personal = plain("public", "personal_events", "e", "id", "personal_event")
            .and_where(Expr::col(("e", "user_id")).equals(("a", "id")))
            .take();
        let availability = plain("public", "lecturer_availability", "e", "id", "availability")
            .and_where(Expr::col(("e", "user_id")).equals(("a", "id")))
            .take();
        let saved = plain("private", "saved_job_views", "v", "id", "saved_job_view")
            .and_where(Expr::col(("v", "user_id")).equals(("a", "id")))
            .take();
        let contract = plain("public", "contracts", "c", "id", "contract")
            .and_where(
                Expr::col(("a", "contracts")).and(
                    Expr::col(("c", "user_id"))
                        .equals(("a", "id"))
                        .or(Expr::col(("a", "read_contracts"))),
                ),
            )
            .take();
        let invoices = plain("public", "invoices", "i", "id", "invoice")
            .and_where(Expr::col(("a", "finance")))
            .take();
        let payments = Query::select()
            .expr_as(Expr::col(("p", "id")), "id")
            .expr_as(no_label(), "label")
            .from_as(("public", "payment_records"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "id")).equals(("p", "invoice_id")),
            )
            .and_where(
                Expr::col(("a", "kind"))
                    .eq("payment")
                    .and(Expr::col(("a", "finance"))),
            )
            .take();
        let chats = Query::select()
            .expr_as(Expr::col(("r", "id")), "id")
            .expr_as(no_label(), "label")
            .from_as(("public", "chat_rooms"), "r")
            .and_where(Expr::col(("a", "kind")).eq("chat_room"))
            .and_where(
                Expr::col(("r", "id")).in_subquery(
                    Query::select()
                        .column("id")
                        .from(("private", "reader_task_rooms"))
                        .take(),
                ),
            )
            .and_where(
                Expr::col(("r", "owner_id"))
                    .eq(Expr::col(("a", "id")))
                    .or(Expr::col(("r", "kind"))
                        .is_in(["participant_course", "lecturer_course"])
                        .and(Expr::col(("a", "courses")))),
            )
            .take();
        let messages = Query::select()
            .expr_as(Expr::col(("m", "id")), "id")
            .expr_as(no_label(), "label")
            .from_as(("public", "messages"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id")).equals(("m", "room_id")),
            )
            .and_where(Expr::col(("a", "kind")).eq("message"))
            .and_where(
                Expr::col(("r", "id")).in_subquery(
                    Query::select()
                        .column("id")
                        .from(("private", "reader_task_rooms"))
                        .take(),
                ),
            )
            .and_where(
                Expr::col(("m", "sender_id"))
                    .eq(Expr::col(("a", "id")))
                    .or(Expr::col(("r", "kind")).ne("dm").and(
                        Expr::col(("r", "owner_id"))
                            .eq(Expr::col(("a", "id")))
                            .or(Expr::col(("a", "moderate"))),
                    )),
            )
            .take();
        let docs = Query::select()
            .expr_as(Expr::col(("d", "id")), "id")
            .expr_as(no_label(), "label")
            .from_as(("public", "documents"), "d")
            .and_where(Expr::col(("a", "kind")).eq("document"))
            .and_where(Expr::col(("d", "kind")).is_not_in([
                "organisation_contract",
                "portfolio_evidence",
                "expense_receipt",
            ]))
            .and_where(
                Expr::col(("d", "owner_id"))
                    .eq(Expr::col(("a", "id")))
                    .or(Expr::col(("a", "manager"))
                        .and(Expr::col(("a", "jobs")))
                        .and(Expr::col(("d", "scope")).is_in(["job_before", "job_after"]))
                        .and(Expr::col(("d", "kind")).eq("material"))
                        .and(
                            Expr::col(("d", "job_id")).in_subquery(
                                Query::select()
                                    .column("id")
                                    .from(("private", "reader_visible_jobs"))
                                    .take(),
                            ),
                        )
                        .and(Expr::exists(
                            Query::select()
                                .expr(Expr::val(1))
                                .from_as(("private", "learning_file_documents"), "f")
                                .and_where(Expr::col(("f", "id")).equals(("d", "id")))
                                .and_where(Expr::col(("f", "unfenced")))
                                .and_where(Expr::col(("f", "restorable")))
                                .and_where(Expr::col(("f", "deleted_at")).is_null())
                                .take(),
                        ))),
            )
            .take();
        let jobs = Query::select()
            .expr_as(Expr::col(("j", "id")), "id")
            .expr_as(Expr::col(("j", "title")), "label")
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("a", "kind")).eq("job"))
            .and_where(
                Expr::col(("a", "manager")).or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_job_owners"), "w")
                        .join_as(
                            JoinType::InnerJoin,
                            ("private", "dashboard_memberships"),
                            "m",
                            Expr::col(("m", "organisation_id")).equals(("w", "organisation_id")),
                        )
                        .and_where(Expr::col(("w", "job_id")).equals(("j", "id")))
                        .take(),
                )),
            )
            .take();
        let contacts = selected(
            Expr::col(("c", "id")),
            Expr::col(("c", "name")),
            ("public", "organisation_contacts"),
            "c",
            Expr::col(("a", "kind"))
                .eq("organisation_contact")
                .and(Expr::col(("a", "manager")).or(Expr::col(("a", "companies")))),
        );
        let course_runs = Query::select()
            .expr_as(Expr::col(("r", "id")), "id")
            .expr_as(Expr::col(("t", "title")), "label")
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .and_where(Expr::col(("a", "kind")).eq("course_run"))
            .and_where(
                Expr::col(("a", "manager")).or(Expr::col(("a", "courses")).or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_deletion_courses"), "d")
                        .and_where(Expr::col(("d", "id")).equals(("r", "id")))
                        .and_where(Expr::col(("d", "kind")).eq("course_run"))
                        .and_where(
                            Expr::col(("d", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                ))),
            )
            .take();
        let templates = Query::select()
            .expr_as(Expr::col(("t", "id")), "id")
            .expr_as(Expr::col(("t", "title")), "label")
            .from_as(("public", "course_templates"), "t")
            .and_where(Expr::col(("a", "kind")).eq("course_template"))
            .and_where(
                Expr::col(("a", "manager")).or(Expr::col(("a", "courses")).or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_deletion_courses"), "d")
                        .and_where(Expr::col(("d", "id")).equals(("t", "id")))
                        .and_where(Expr::col(("d", "kind")).eq("course_template"))
                        .and_where(
                            Expr::col(("d", "organisation_id"))
                                .equals(("t", "owner_organisation_id")),
                        )
                        .take(),
                ))),
            )
            .take();
        let organisations = Query::select()
            .expr_as(Expr::col(("o", "id")), "id")
            .expr_as(Expr::col(("o", "name")), "label")
            .from_as(("public", "organisations"), "o")
            .and_where(
                Expr::col(("a", "kind"))
                    .eq("organisation")
                    .and(Expr::col(("a", "manager"))),
            )
            .take();
        let topics = Query::select()
            .expr_as(Expr::col(("q", "id")), "id")
            .expr_as(Expr::col(("q", "label_de")), "label")
            .from_as(("public", "topics"), "q")
            .and_where(
                Expr::col(("a", "kind"))
                    .eq("topic")
                    .and(Expr::col(("a", "manager"))),
            )
            .take();
        let blocks = Query::select()
            .expr_as(Expr::col(("b", "id")), "id")
            .expr_as(Expr::col(("b", "title")), "label")
            .from_as(("public", "building_blocks"), "b")
            .and_where(
                Expr::col(("a", "kind"))
                    .eq("building_block")
                    .and(Expr::col(("a", "manager"))),
            )
            .take();
        let claims = plain("public", "job_claims", "c", "id", "assignment")
            .and_where(Expr::col(("a", "manager")))
            .take();
        let sessions = plain("public", "course_sessions", "s", "id", "course_session")
            .and_where(Expr::col(("a", "manager")))
            .take();
        let wiki = plain("public", "wiki_pages", "w", "id", "wiki_page")
            .and_where(Expr::col(("a", "manager")))
            .take();
        let threads = plain("public", "forum_threads", "t", "id", "forum_thread")
            .and_where(Expr::col(("a", "manager")))
            .take();
        let posts = plain("public", "forum_posts", "p", "id", "forum_post")
            .and_where(Expr::col(("a", "manager")))
            .take();
        let comments = plain(
            "private",
            "resource_comments",
            "c",
            "id",
            "resource_comment",
        )
        .and_where(Expr::col(("a", "manager")))
        .take();
        let reviews = plain("public", "course_reviews", "c", "id", "course_review")
            .and_where(Expr::col(("a", "manager")))
            .take();
        let announcements = plain("private", "portal_announcements", "n", "id", "announcement")
            .and_where(Expr::col(("a", "manager")))
            .take();
        let events = plain("public", "global_events", "e", "id", "global_event")
            .and_where(Expr::col(("a", "manager")))
            .take();
        let mut union = profiles;
        for query in [
            personal,
            availability,
            saved,
            contract,
            invoices,
            payments,
            chats,
            messages,
            docs,
            jobs,
            contacts,
            course_runs,
            templates,
            organisations,
            topics,
            blocks,
            claims,
            sessions,
            wiki,
            threads,
            posts,
            comments,
            reviews,
            announcements,
            events,
        ] {
            union.union(UnionType::All, query);
        }
        union.take()
    }

    pub(super) fn rows() -> SelectStatement {
        Query::select()
            .columns([("d", "id"), ("d", "label")])
            .from_as(("private", "deletion_index_actor"), "a")
            .join_lateral(JoinType::InnerJoin, resources(), "d", Expr::val(true))
            .and_where(Expr::col(("a", "route")).eq("/rpc/deletion_resources"))
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;
        #[test]
        fn registry_resources_keep_subject_gates_and_admin_fallbacks() {
            let sql = rows().to_string(PostgresQueryBuilder);
            assert!(sql.contains("reader_task_rooms"));
            assert!(sql.contains("learning_file_documents"));
            assert!(sql.contains("authority_rank"));
            assert!(sql.contains("/rpc/deletion_resources"));
            assert!(sql.contains("UNION ALL"));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("deletion_index_actor", actor()),
    built_view!("reader_deletion_courses", courses::rows()),
    built_view!("deletion_index_resources", resources::rows()),
    built_view!("deletion_index_operations", operations::rows()),
];

fn exists(table: (&'static str, &'static str), alias: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(table, alias)
            .and_where(predicate)
            .take(),
    )
}

fn actor() -> SelectStatement {
    let manager = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "p",
                Expr::col(("p", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("u", "role")).is_in(["owner", "admin"]))
            .and_where(Expr::col(("p", "permission")).eq("users.manage"))
            .take(),
    );
    let rank = Expr::case(role("admin"), 3)
        .case(role("management"), 2)
        .case(
            any_role(&[
                "lecturer",
                "senior_lecturer",
                "client",
                "guest",
                "participant",
            ]),
            1,
        )
        .finally(0);
    Query::select()
        .column(("a", "id"))
        .expr_as(path(), "route")
        .expr_as(optional_setting("luminovia.deletion_kind"), "kind")
        .expr_as(manager, "manager")
        .expr_as(grant("users.roles.manage"), "roles")
        .expr_as(grant("contracts.manage"), "contracts")
        .expr_as(grant("contracts.read"), "read_contracts")
        .expr_as(grant("finance.manage"), "finance")
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(grant("organisations.manage"), "companies")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("chat.moderate"), "moderate")
        .expr_as(role("client"), "client")
        .expr_as(rank, "authority_rank")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::col(("i", "edition")).eq("internal"),
        )
        .and_where(Expr::col(("a", "operational")))
        .and_where(Expr::col(("a", "id")).eq(uid()))
        .and_where(path().is_in([
            "/rpc/deletion_access",
            "/rpc/deletion_resources",
            "/rpc/deletion_operations",
            "/rpc/deletion_status",
        ]))
        .take()
}
