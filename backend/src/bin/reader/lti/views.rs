use crate::commands::{path, setting, setting_uuid, uid};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType,
    WithClause,
    extension::postgres::{PgBinOper, PgFunc, json_table::Column},
};

fn now() -> Expr {
    Expr::from(Func::cust("pg_catalog.clock_timestamp"))
}

pub(super) fn placement_session() -> SelectStatement {
    let session_id = Expr::from(
        Func::cust("NULLIF")
            .arg(
                Func::cust("pg_catalog.jsonb_extract_path_text")
                    .arg(Func::cust("auth.jwt"))
                    .arg("session_id"),
            )
            .arg(""),
    )
    .cast_as("uuid");
    Query::select()
        .column(("s", "id"))
        .from_as(("auth", "sessions"), "s")
        .and_where(Expr::col(("s", "user_id")).eq(uid()))
        .and_where(Expr::col(("s", "id")).eq(session_id))
        .and_where(path().is_in([
            "/rpc/lti_deep_link_review",
            "/rpc/prepare_lti_launch",
            "/rpc/prepare_lti_placement",
            "/rpc/consume_lti_launch",
            "/rpc/lti_begin_dynamic_registration",
        ]))
        .and_where(
            Expr::col(("s", "not_after"))
                .is_null()
                .or(Expr::col(("s", "not_after")).gt(now())),
        )
        .take()
}

pub(super) fn placement_session_disabled() -> SelectStatement {
    Query::select()
        .expr_as(Expr::val(Option::<String>::None).cast_as("uuid"), "id")
        .and_where(Expr::val(false))
        .take()
}

pub(super) fn lti_placement_scope() -> SelectStatement {
    let route = Expr::col(("k", "route"));
    let key = Expr::col(("k", "key"));
    let intent = Expr::col(("k", "intent"));
    let context_id = setting_uuid("luminovia.placement_run");

    let selection = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lti_deep_link_selections"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "placement_session"),
                "a",
                Expr::col(("a", "id")).equals(("s", "session_id")),
            )
            .and_where(Expr::col(("s", "id")).eq(key.clone()))
            .and_where(Expr::col(("s", "registration_id")).equals(("r", "id")))
            .and_where(Expr::col(("s", "actor")).eq(uid()))
            .and_where(Expr::col(("s", "responded")))
            .and_where(Expr::col(("s", "expires_at")).gt(now()))
            .take(),
    );
    let resource_link = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lti_resource_links"), "l")
            .and_where(Expr::col(("l", "id")).eq(key.clone()))
            .and_where(Expr::col(("l", "registration_id")).equals(("r", "id")))
            .take(),
    );
    let valid_registration = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lti_course_registrations"), "r")
            .and_where(Expr::col(("r", "run_id")).equals(("c", "id")))
            .and_where(
                route
                    .clone()
                    .ne("/rpc/lti_deep_link_review")
                    .and(Expr::col(("r", "id")).eq(key.clone()))
                    .or(route.clone().eq("/rpc/lti_deep_link_review").and(
                        intent
                            .clone()
                            .eq("withdraw")
                            .and(resource_link)
                            .or(intent.is_in(["read", "publish"]).and(selection)),
                    )),
            )
            .take(),
    );
    let route_run = route.clone().is_in([
        "/rpc/course_lti_tools",
        "/rpc/save_course_lti_tool",
        "/rpc/course_xapi_statements",
        "/rpc/course_xapi_delivery_monitor",
    ]);
    let registration_route = route.clone().is_in([
        "/rpc/course_lti_ags_grades",
        "/rpc/configure_course_lti_ags",
        "/rpc/configure_course_lti_advantage",
        "/rpc/configure_course_lti_deep_link",
        "/rpc/lti_deep_link_review",
    ]);
    let join_condition = route_run
        .and(Expr::col(("c", "id")).eq(context_id))
        .or(registration_route.and(valid_registration));

    let invalid_registration = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lti_course_registrations"), "r")
            .and_where(Expr::col(("r", "id")).eq(key.clone()))
            .and_where(Expr::col(("r", "run_id")).ne(Expr::col(("c", "id"))))
            .take(),
    );
    let tools = route.clone().eq("/rpc/course_lti_tools").and(
        Expr::col(("c", "manager"))
            .or(Expr::col(("c", "teacher")))
            .or(Expr::col(("c", "learner"))),
    );
    let save_tool = route
        .clone()
        .eq("/rpc/save_course_lti_tool")
        .and(Expr::col(("c", "manager")))
        .and(Expr::col(("c", "writable")))
        .and(Expr::not(invalid_registration));
    let grades = route
        .clone()
        .eq("/rpc/course_lti_ags_grades")
        .and(Expr::col(("c", "manager")).or(Expr::col(("c", "teacher"))));
    let deep_review = route
        .clone()
        .eq("/rpc/lti_deep_link_review")
        .and(Expr::col(("c", "manager")).or(Expr::col(("c", "teacher"))))
        .and(Expr::col(("c", "writable")));
    let xapi_manager = Expr::col(("c", "manager")).and(route.clone().is_in([
        "/rpc/course_xapi_statements",
        "/rpc/course_xapi_delivery_monitor",
    ]));
    let configure = Expr::col(("c", "manager"))
        .and(Expr::col(("c", "writable")))
        .and(route.is_in([
            "/rpc/configure_course_lti_ags",
            "/rpc/configure_course_lti_advantage",
            "/rpc/configure_course_lti_deep_link",
        ]));
    let premium =
        Expr::col(("c", "premium")).and(grades.or(deep_review).or(xapi_manager).or(configure));
    let visible = tools.or(save_tool).or(premium);
    let keys = Query::select()
        .expr_as(path(), "route")
        .expr_as(setting_uuid("luminovia.placement_key"), "key")
        .expr_as(setting("luminovia.placement_intent"), "intent")
        .take();

    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("c", "manager"),
            ("c", "teacher"),
            ("c", "learner"),
            ("c", "writable"),
            ("c", "premium"),
        ])
        .columns([("k", "route"), ("k", "key"), ("k", "intent")])
        .from_subquery(keys, "k")
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_context"),
            "c",
            join_condition,
        )
        .and_where(visible)
        .take()
}

pub(super) fn placement_registration_facts() -> SelectStatement {
    Query::select()
        .column(("r", "id"))
        .from_as(("private", "lti_course_registrations"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lti_placement_scope"),
            "c",
            Expr::col(("c", "id")).equals(("r", "run_id")),
        )
        .and_where(Expr::col(("c", "route")).eq("/rpc/save_course_lti_tool"))
        .take()
}

pub(super) fn placement_visible() -> SelectStatement {
    let has_columns = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lti_ags_lineitems"), "m")
            .and_where(Expr::col(("m", "registration_id")).equals(("r", "id")))
            .and_where(Expr::col(("m", "archived_at")).is_null())
            .take(),
    );
    let has_lineitems = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lti_ags_lineitems"), "m")
            .and_where(Expr::col(("m", "registration_id")).equals(("r", "id")))
            .take(),
    );
    let has_links = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "lti_resource_links"), "l")
            .and_where(Expr::col(("l", "registration_id")).equals(("r", "id")))
            .take(),
    );
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "title"),
            ("r", "active"),
            ("r", "version"),
            ("r", "target_uri"),
            ("r", "ags_enabled"),
        ])
        .expr_as(Expr::col(("r", "tool_public_key")).is_not_null(), "pinned")
        .expr_as(Expr::col(("r", "deep_link_uri")).is_not_null(), "picker")
        .expr_as(has_columns, "has_columns")
        .expr_as(
            Expr::case(Expr::col(("c", "manager")), Expr::col(("r", "client_id"))),
            "client_id",
        )
        .expr_as(
            Expr::case(Expr::col(("c", "manager")), Expr::col(("r", "login_uri"))),
            "login_uri",
        )
        .expr_as(
            Expr::case(
                Expr::col(("c", "manager")),
                Expr::col(("r", "redirect_uri")),
            ),
            "redirect_uri",
        )
        .expr_as(
            Expr::case(
                Expr::col(("c", "manager")),
                Expr::col(("r", "nrps_enabled")),
            ),
            "nrps_enabled",
        )
        .expr_as(
            Expr::case(
                Expr::col(("c", "manager")),
                Expr::col(("r", "tool_public_key")),
            ),
            "tool_public_key",
        )
        .expr_as(
            Expr::case(
                Expr::col(("c", "manager")),
                Expr::col(("r", "deep_link_uri")),
            ),
            "deep_link_uri",
        )
        .from_as(("private", "lti_placement_scope"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lti_course_registrations"),
            "r",
            Expr::col(("r", "run_id")).equals(("c", "id")),
        )
        .and_where(
            Expr::col(("c", "route")).is_in(["/rpc/course_lti_tools", "/rpc/save_course_lti_tool"]),
        )
        .and_where(Expr::col(("r", "active")).or(Expr::col(("c", "manager"))))
        .and_where(
            Expr::col(("c", "premium")).or(Expr::col(("r", "nrps_enabled"))
                .not()
                .and(Expr::col(("r", "ags_enabled")).not())
                .and(Expr::col(("r", "deep_link_uri")).is_null())
                .and(Expr::col(("r", "tool_public_key")).is_null())
                .and(Expr::not(has_lineitems))
                .and(Expr::not(has_links))),
        )
        .take()
}

pub(super) fn placement_links() -> SelectStatement {
    Query::select()
        .columns([
            ("l", "id"),
            ("l", "title"),
            ("l", "target_uri"),
            ("l", "registration_id"),
        ])
        .from_as(("private", "lti_resource_links"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("private", "placement_visible"),
            "r",
            Expr::col(("r", "id")).equals(("l", "registration_id")),
        )
        .and_where(Expr::col(("l", "active")))
        .take()
}

pub(super) fn placement_roster() -> SelectStatement {
    Query::select()
        .distinct()
        .expr_as(Expr::col(("c", "id")), "run_id")
        .columns([
            ("c", "organisation_id"),
            ("e", "user_id"),
            ("p", "display_name"),
            ("c", "route"),
            ("c", "key"),
        ])
        .from_as(("private", "lti_placement_scope"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).eq("participant")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "organisation_id")).equals(("c", "organisation_id")))
                .and(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(
            Expr::col(("c", "route"))
                .is_in(["/rpc/course_lti_ags_grades", "/rpc/course_xapi_statements"]),
        )
        .take()
}

pub(super) fn placement_columns() -> SelectStatement {
    Query::select()
        .columns([("m", "id"), ("m", "label")])
        .expr_as(Expr::col(("m", "score_maximum")), "maximum")
        .from_as(("private", "lti_placement_scope"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lti_ags_lineitems"),
            "m",
            Expr::col(("m", "registration_id"))
                .equals(("c", "key"))
                .and(Expr::col(("m", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("c", "route")).eq("/rpc/course_lti_ags_grades"))
        .take()
}

pub(super) fn placement_scores() -> SelectStatement {
    Query::select()
        .columns([("g", "line_item_id"), ("s", "subject_id")])
        .expr_as(Expr::col(("p", "display_name")), "name")
        .columns([
            ("g", "score_ratio"),
            ("m", "score_maximum"),
            ("g", "grading_progress"),
            ("g", "comment"),
        ])
        .from_as(("private", "placement_roster"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lti_subjects"),
            "s",
            Expr::col(("s", "registration_id"))
                .equals(("p", "key"))
                .and(Expr::col(("s", "user_id")).equals(("p", "user_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lti_ags_results"),
            "g",
            Expr::col(("g", "registration_id"))
                .equals(("s", "registration_id"))
                .and(Expr::col(("g", "subject_id")).equals(("s", "subject_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lti_ags_lineitems"),
            "m",
            Expr::col(("m", "registration_id"))
                .equals(("p", "key"))
                .and(Expr::col(("m", "id")).equals(("g", "line_item_id"))),
        )
        .and_where(Expr::col(("p", "route")).eq("/rpc/course_lti_ags_grades"))
        .and_where(Expr::col(("m", "archived_at")).is_null())
        .take()
}

pub(super) fn placement_stage() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("c", "id")), "run_id")
        .columns([
            ("s", "id"),
            ("s", "registration_id"),
            ("s", "selection"),
            ("r", "ags_enabled"),
        ])
        .from_as(("private", "lti_placement_scope"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lti_deep_link_selections"),
            "s",
            Expr::col(("s", "id"))
                .equals(("c", "key"))
                .and(Expr::col(("s", "actor")).eq(uid()))
                .and(Expr::col(("s", "responded"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "placement_session"),
            "a",
            Expr::col(("a", "id")).equals(("s", "session_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lti_course_registrations"),
            "r",
            Expr::col(("r", "id"))
                .equals(("s", "registration_id"))
                .and(Expr::col(("r", "run_id")).equals(("c", "id")))
                .and(Expr::col(("r", "version")).equals(("s", "registration_version")))
                .and(Expr::col(("r", "active")))
                .and(Expr::col(("r", "deep_link_uri")).is_not_null())
                .and(Expr::col(("r", "tool_public_key")).is_not_null()),
        )
        .and_where(Expr::col(("c", "route")).eq("/rpc/lti_deep_link_review"))
        .and_where(Expr::col(("c", "intent")).is_in(["read", "publish"]))
        .and_where(Expr::col(("s", "expires_at")).gt(now()))
        .take()
}

pub(super) fn placement_delivery() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "through"),
            ("s", "reported_at"),
            ("s", "submitted"),
            ("s", "retries"),
            ("s", "failure"),
        ])
        .from_as(("private", "lti_placement_scope"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_xapi_delivery_status"),
            "s",
            Expr::col(("s", "run_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "route")).eq("/rpc/course_xapi_delivery_monitor"))
        .take()
}

fn cte(name: &'static str, query: SelectStatement, materialized: bool) -> CommonTableExpression {
    let mut cte = CommonTableExpression::new()
        .table_name(name)
        .query(query)
        .to_owned();
    cte.materialized(materialized);
    cte
}

fn null_as(ty: &'static str) -> Expr {
    Expr::val(Option::<String>::None).cast_as(ty)
}

fn json_get(value: Expr, index: Expr) -> Expr {
    value.binary(PgBinOper::GetJsonField, index)
}

pub(super) fn placement_statement_facts() -> SelectStatement {
    // Bind to the actual SQLx wire statement. Embedding the query text here
    // would make its own view name appear as a recursive dependency.
    let pin = luminovia_backend::invoice_repository::placement_facts_signature();
    let query_matches =
        crate::statement_digest::signature_hash(Func::cust("pg_catalog.current_query").into()).eq(
            luminovia_backend::invoice_repository::activity_fingerprint(pin),
        );
    let roster = Query::select()
        .columns([("p", "run_id"), ("p", "organisation_id"), ("p", "user_id")])
        .expr_as(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.xapi_start"))
                    .arg(""),
            )
            .cast_as("timestamptz"),
            "lo",
        )
        .expr_as(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.xapi_end"))
                    .arg(""),
            )
            .cast_as("timestamptz"),
            "hi",
        )
        .from_as(("private", "placement_roster"), "p")
        .and_where(Expr::col(("p", "route")).eq("/rpc/course_xapi_statements"))
        .and_where(query_matches)
        .take();
    let attempts = Query::select()
        .columns([
            ("a", "id"),
            ("a", "user_id"),
            ("a", "run_id"),
            ("a", "created_at"),
            ("a", "quiz_version"),
            ("a", "request_id"),
            ("a", "score"),
            ("a", "passed"),
            ("a", "answers"),
        ])
        .from_as("roster", "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quiz_attempts"),
            "a",
            Expr::col(("a", "run_id"))
                .equals(("r", "run_id"))
                .and(Expr::col(("a", "user_id")).equals(("r", "user_id"))),
        )
        .and_where(Expr::col(("a", "created_at")).gte(Expr::col(("r", "lo"))))
        .and_where(Expr::col(("a", "created_at")).lt(Expr::col(("r", "hi"))))
        .limit(2001)
        .take();

    let mut attempt_facts = Query::select()
        .column(("a", "id"))
        .column(("a", "user_id"))
        .column(("a", "created_at"))
        .expr(Expr::val("attempt"))
        .expr(Expr::val(""))
        .expr_as(Expr::col(("a", "quiz_version")), "version")
        .expr(null_as("jsonb"))
        .expr_as(Expr::col(("a", "score")).cast_as("text"), "score")
        .expr_as(Expr::col(("a", "passed")).cast_as("text"), "passed")
        .expr(null_as("integer"))
        .expr(null_as("jsonb"))
        .expr(null_as("jsonb"))
        .expr(null_as("integer"))
        .from_as("attempts", "a")
        .take();

    let answer_table = PgFunc::json_table(Expr::col(("a", "answers")), "strict $[*]")
        .for_ordinality("idx")
        .column(
            Column::new("value", "jsonb")
                .path("$")
                .format_json()
                .error_on_error(),
        )
        .error_on_error()
        .build();
    let selected_position = Expr::case(
        Expr::col(("answer", "idx"))
            .gte(
                Func::cust("pg_catalog.array_lower")
                    .arg(Expr::col(("d", "positions")))
                    .arg(1),
            )
            .and(
                Expr::col(("answer", "idx")).lte(
                    Func::cust("pg_catalog.array_upper")
                        .arg(Expr::col(("d", "positions")))
                        .arg(1),
                ),
            ),
        Func::cust("pg_catalog.jsonb_extract_path_text")
            .arg(Func::cust("pg_catalog.to_jsonb").arg(Expr::col(("d", "positions"))))
            .arg(
                Expr::col(("answer", "idx"))
                    .sub(
                        Func::cust("pg_catalog.array_lower")
                            .arg(Expr::col(("d", "positions")))
                            .arg(1),
                    )
                    .cast_as("text"),
            )
            .cast_as("integer"),
    )
    .finally(null_as("integer"));
    let h5p_answer = Query::select()
        .column(("a", "id"))
        .column(("a", "user_id"))
        .column(("a", "created_at"))
        .expr(Expr::val("h5p-answer"))
        .expr_as(Expr::col(("s", "position")).cast_as("text"), "part")
        .expr_as(Expr::col(("a", "quiz_version")), "version")
        .column(("answer", "value"))
        .expr(null_as("text"))
        .expr(null_as("text"))
        .expr_as(
            Func::cust("pg_catalog.jsonb_array_length").arg(json_get(
                json_get(Expr::col(("q", "questions")), Expr::col(("s", "position"))),
                Expr::val("options"),
            )),
            "option_count",
        )
        .expr(json_get(
            json_get(Expr::col(("q", "questions")), Expr::col(("s", "position"))),
            Expr::val("correct"),
        ))
        .expr(null_as("jsonb"))
        .expr(null_as("integer"))
        .from_as("attempts", "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quiz_versions"),
            "q",
            Expr::col(("q", "run_id"))
                .equals(("a", "run_id"))
                .and(Expr::col(("q", "version")).equals(("a", "quiz_version"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_quiz_pool_draws"),
            "d",
            Expr::col(("d", "run_id"))
                .equals(("a", "run_id"))
                .and(Expr::col(("d", "quiz_version")).equals(("a", "quiz_version")))
                .and(Expr::col(("d", "user_id")).equals(("a", "user_id")))
                .and(Expr::col(("d", "request_id")).equals(("a", "request_id"))),
        )
        .join_lateral(
            JoinType::InnerJoin,
            Query::select()
                .columns([("answer", "idx"), ("answer", "value")])
                .from_function(answer_table, "answer")
                .take(),
            "answer",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quiz_bank_sources"),
            "s",
            Expr::col(("s", "run_id"))
                .equals(("a", "run_id"))
                .and(Expr::col(("s", "quiz_version")).equals(("a", "quiz_version")))
                .and(
                    Expr::col(("s", "position")).eq(Expr::case(
                        Expr::col(("d", "request_id")).is_null(),
                        Expr::col(("answer", "idx")).sub(1),
                    )
                    .finally(selected_position)),
                ),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "lms_h5p_question_imports"),
            "h",
            Expr::col(("h", "question_id")).equals(("s", "question_id")),
        )
        .and_where(
            Func::cust("pg_catalog.jsonb_typeof")
                .arg(Expr::col(("answer", "value")))
                .eq("number"),
        )
        .take();
    attempt_facts.union(UnionType::All, h5p_answer);

    let completion = event_fact("created_at", "completion");
    let revocation = event_fact("revoked_at", "revocation");

    let weighted = weighted_fact();
    let text_exam = text_exam_fact();
    let h5p_playback = playback_fact("course_h5p_packages", "course_h5p_progress", true);
    let scorm_playback = playback_fact("course_scorm_packages", "course_scorm_progress", false);

    attempt_facts.union(UnionType::All, completion);
    attempt_facts.union(UnionType::All, revocation);
    attempt_facts.union(UnionType::All, weighted);
    attempt_facts.union(UnionType::All, text_exam);
    attempt_facts.union(UnionType::All, h5p_playback);
    attempt_facts.union(UnionType::All, scorm_playback);
    let facts = attempt_facts.take();
    let mut facts_cte = cte("facts", facts, false);
    facts_cte.columns([
        "id",
        "user_id",
        "happened",
        "kind",
        "part",
        "version",
        "data",
        "score",
        "passed",
        "option_count",
        "correct",
        "maximums",
        "threshold",
    ]);
    let with = WithClause::new()
        .cte(cte("roster", roster, true))
        .cte(cte("attempts", attempts, true))
        .cte(facts_cte)
        .to_owned();
    Query::select()
        .columns([
            ("b", "happened"),
            ("b", "kind"),
            ("b", "version"),
            ("b", "data"),
        ])
        .expr_as(Expr::col(("b", "id")), "source_id")
        .columns([
            ("b", "user_id"),
            ("r", "organisation_id"),
            ("b", "part"),
            ("b", "score"),
            ("b", "passed"),
            ("b", "option_count"),
            ("b", "correct"),
            ("b", "maximums"),
            ("b", "threshold"),
        ])
        .from_as("facts", "b")
        .join_as(
            JoinType::InnerJoin,
            "roster",
            "r",
            Expr::col(("r", "user_id")).equals(("b", "user_id")),
        )
        .with_cte(with)
        .limit(2001)
        .take()
}

fn event_fact(happened: &'static str, kind: &'static str) -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("c", "user_id"), ("c", happened)])
        .expr(Expr::val(kind))
        .expr(Expr::val(""))
        .expr(null_as("integer"))
        .expr(null_as("jsonb"))
        .expr(null_as("text"))
        .expr(null_as("text"))
        .expr(null_as("integer"))
        .expr(null_as("jsonb"))
        .expr(null_as("jsonb"))
        .expr(null_as("integer"))
        .from_as("roster", "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_completion_records"),
            "c",
            Expr::col(("c", "run_id"))
                .equals(("r", "run_id"))
                .and(Expr::col(("c", "user_id")).equals(("r", "user_id"))),
        )
        .and_where(Expr::col(("c", happened)).gte(Expr::col(("r", "lo"))))
        .and_where(Expr::col(("c", happened)).lt(Expr::col(("r", "hi"))))
        .take()
}

fn weighted_fact() -> SelectStatement {
    Query::select()
        .columns([("g", "run_id"), ("g", "user_id"), ("g", "released_at")])
        .expr(Expr::val("weighted-grade"))
        .expr_as(Expr::col(("g", "revision")).cast_as("text"), "part")
        .expr(null_as("integer"))
        .expr(null_as("jsonb"))
        .expr(
            Func::cust("pg_catalog.jsonb_extract_path_text")
                .arg(Expr::col(("v", "snapshot")))
                .arg("percent"),
        )
        .expr(
            Func::cust("pg_catalog.jsonb_extract_path_text")
                .arg(Expr::col(("v", "snapshot")))
                .arg("passed"),
        )
        .expr(null_as("integer"))
        .expr(null_as("jsonb"))
        .expr(null_as("jsonb"))
        .expr(null_as("integer"))
        .from_as("roster", "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_weighted_releases"),
            "g",
            Expr::col(("g", "run_id"))
                .equals(("r", "run_id"))
                .and(Expr::col(("g", "user_id")).equals(("r", "user_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_weighted_reviews"),
            "v",
            Expr::col(("v", "run_id"))
                .equals(("g", "run_id"))
                .and(Expr::col(("v", "user_id")).equals(("g", "user_id")))
                .and(Expr::col(("v", "revision")).equals(("g", "review_revision"))),
        )
        .and_where(Expr::col(("g", "released_at")).gte(Expr::col(("r", "lo"))))
        .and_where(Expr::col(("g", "released_at")).lt(Expr::col(("r", "hi"))))
        .take()
}

fn text_exam_fact() -> SelectStatement {
    let max_points = Func::cust("pg_catalog.jsonb_path_query_array")
        .arg(Expr::col(("e", "questions")))
        .arg("$[*].max_points");
    Query::select()
        .columns([("v", "run_id"), ("v", "learner_id"), ("v", "released_at")])
        .expr(Expr::val("text-exam"))
        .expr_as(Expr::col(("v", "revision")).cast_as("text"), "part")
        .expr_as(Expr::col(("v", "exam_revision")), "version")
        .column(("v", "points"))
        .expr(null_as("text"))
        .expr(null_as("text"))
        .expr(null_as("integer"))
        .expr(null_as("jsonb"))
        .expr(max_points)
        .column(("e", "pass_percent"))
        .from_as("roster", "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_text_exam_reviews"),
            "v",
            Expr::col(("v", "run_id"))
                .equals(("r", "run_id"))
                .and(Expr::col(("v", "learner_id")).equals(("r", "user_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_text_exam_versions"),
            "e",
            Expr::col(("e", "run_id"))
                .equals(("v", "run_id"))
                .and(Expr::col(("e", "revision")).equals(("v", "exam_revision"))),
        )
        .and_where(Expr::col(("v", "released_at")).gte(Expr::col(("r", "lo"))))
        .and_where(Expr::col(("v", "released_at")).lt(Expr::col(("r", "hi"))))
        .take()
}

fn playback_fact(
    package_table: &'static str,
    progress_table: &'static str,
    h5p: bool,
) -> SelectStatement {
    let mut query = Query::select();
    query
        .columns([("p", "version_id"), ("p", "user_id"), ("p", "completed_at")])
        .expr(Expr::val(if h5p {
            "h5p-playback"
        } else {
            "scorm-playback"
        }));
    if h5p {
        query.expr(Expr::val(""));
    } else {
        query.expr_as(Expr::col(("p", "item_id")).cast_as("text"), "part");
    }
    query
        .expr(null_as("integer"))
        .expr(null_as("jsonb"))
        .expr(null_as("text"))
        .expr(null_as("text"))
        .expr(null_as("integer"))
        .expr(null_as("jsonb"))
        .expr(null_as("jsonb"))
        .expr(null_as("integer"))
        .from_as("roster", "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", package_table),
            "h",
            Expr::col(("h", "run_id")).equals(("r", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", progress_table),
            "p",
            Expr::col(("p", "version_id"))
                .equals(("h", "version_id"))
                .and(Expr::col(("p", "user_id")).equals(("r", "user_id"))),
        )
        .and_where(Expr::col(("h", "published_at")).is_not_null())
        .and_where(Expr::col(("p", "completed_at")).gte(Expr::col(("r", "lo"))))
        .and_where(Expr::col(("p", "completed_at")).lt(Expr::col(("r", "hi"))));
    if h5p {
        query.and_where(Expr::col(("h", "practice")).not());
    } else {
        query.and_where(Expr::col(("p", "reportable")));
    }
    query.take()
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn statement_export_keeps_fixed_query_pin_and_bounded_attempts() {
        let sql = placement_statement_facts().to_string(PostgresQueryBuilder);
        assert!(sql.contains("pg_catalog.current_query()"));
        let pin = luminovia_backend::invoice_repository::placement_facts_signature();
        assert!(sql.contains(&luminovia_backend::invoice_repository::activity_fingerprint(pin)));
        assert!(!sql.contains("placement_statement_facts"));
        assert!(sql.contains("course_quiz_attempts"));
        assert_eq!(sql.matches("LIMIT 2001").count(), 2);
        assert!(sql.contains("JSON_TABLE"));
        assert!(sql.contains("course_text_exam_reviews"));
    }
}
