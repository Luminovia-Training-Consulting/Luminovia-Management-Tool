use crate::qa;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const PORTAL_HTTP_ALIAS_PREFIX: &str = "/functions/v1/portal-api/v1/";

const FEATURE_FIXTURE_OPERATIONS: &[(&str, &[&str])] = &[
    (
        "academy-branding-db-tests.mjs",
        &["export_admin_audit_events"],
    ),
    (
        "academy-course-creation-db-tests.mjs",
        &[
            "course_timeline",
            "course_creator_drafts",
            "course_creator_draft_action",
        ],
    ),
    (
        "course-bulk-archive-db-tests.mjs",
        &["academy_course_archive_runs", "archive_course_runs"],
    ),
    (
        "course-series-db-tests.mjs",
        &["course_series_for_run", "revise_course_series"],
    ),
    (
        "course-scorm-runtime-db-tests.mjs",
        &["read_course_scorm_runtime", "save_course_scorm_runtime"],
    ),
    (
        "learning-program-db-tests.mjs",
        &[
            "set_learning_program_prerequisite",
            "learning_program_grade_report",
            "set_learning_program_path_exception",
            "learning_program_cohort_grades",
            "configure_learning_program_curriculum",
        ],
    ),
    (
        "academy-course-document-db-tests.mjs",
        &[
            "learning_portfolio",
            "learning_portfolio_command",
            "course_gradebook",
            "course_gradebook_history",
            "course_gradebook_export",
            "course_weighted_gradebook",
            "course_weighted_gradebook_command",
            "import_course_exam_grades",
            "set_course_material_metadata",
            "course_completion_status",
        ],
    ),
    (
        "course-workspace-db-tests.mjs",
        &[
            "course_material_metadata_history",
            "course_material_usage",
            "course_material_reuse_targets",
            "reuse_course_material",
            "course_lti_tools",
            "save_course_lti_tool",
            "configure_course_lti_advantage",
            "configure_course_lti_deep_link",
            "lti_deep_link_review",
            "configure_course_lti_ags",
            "course_lti_ags_grades",
            "course_xapi_statements",
            "course_xapi_delivery_monitor",
            "report_course_xapi_delivery",
        ],
    ),
    (
        "course-submissions-db-tests.mjs",
        &["set_course_exam_extra_time"],
    ),
    (
        "academy-course-quiz-pool-db-tests.mjs",
        &["start_course_quiz_pool"],
    ),
    (
        "academy-course-h5p-import-db-tests.mjs",
        &["course_h5p_question_import", "course_h5p_collection_import"],
    ),
    (
        "academy-question-bank-db-tests.mjs",
        &[
            "course_question_bank",
            "course_question_bank_action",
            "save_course_quiz_draft",
        ],
    ),
    (
        "academy-course-competency-db-tests.mjs",
        &["course_competencies", "course_competency_action"],
    ),
    (
        "academy-course-peer-feedback-db-tests.mjs",
        &[
            "course_peer_feedback",
            "course_peer_feedback_attachment",
            "course_peer_feedback_action",
            "course_scorm_packages",
            "course_scorm_action",
        ],
    ),
    (
        "course-assignments-db-tests.mjs",
        &["course_assignments", "course_assignment_action"],
    ),
    (
        "course-completion-policy-db-tests.mjs",
        &[
            "course_completion_policy",
            "course_completion_policy_action",
        ],
    ),
    (
        "academy-course-text-exam-db-tests.mjs",
        &[
            "course_text_exam",
            "course_text_exam_action",
            "course_text_exam_grade_export",
        ],
    ),
    (
        "course-h5p-playback-db-tests.mjs",
        &["course_h5p_packages", "course_h5p_action"],
    ),
    (
        "course-curriculum-catalogue-db-tests.mjs",
        &["course_curriculum_catalogue"],
    ),
];

const EXCLUDED_PATHS: &[&str] = &[
    "/functions/v1/files",
    "/functions/v1/course-documents",
    "/functions/v1/accounts/v1/academy/users",
    "/functions/v1/accounts/v1/academy/company-invitations",
    "/functions/v1/accounts/v1/academy/invitations/{id}/retry",
    "/functions/v1/mail-admin",
    "/functions/v1/human-login",
    "/rest/v1/rpc/academy_administration",
    "/rest/v1/rpc/academy_support_access",
    "/rest/v1/rpc/academy_lecturer_block_organisations",
    "/rest/v1/rpc/company_lecturer_blocks",
    "/rest/v1/rpc/set_company_lecturer_block",
    "/rest/v1/rpc/academy_public_branding",
    "/rest/v1/rpc/academy_course_participation_report",
    "/rest/v1/rpc/company_course_webhook_list",
    "/rest/v1/rpc/company_integration_keys",
    "/rest/v1/rpc/issue_company_integration_key",
    "/rest/v1/rpc/issue_scoped_company_integration_key",
    "/rest/v1/rpc/revoke_company_integration_key",
    "/functions/v1/company-integration",
    "/functions/v1/company-integration/enrolments",
    "/functions/v1/company-integration/participation",
    "/rest/v1/rpc/academy_subscribe_course_webhook",
    "/rest/v1/rpc/academy_revoke_course_webhook",
    "/rest/v1/rpc/save_academy_public_branding",
    "/rest/v1/rpc/save_academy_white_label",
    "/rest/v1/rpc/admin_audit_events",
    "/rest/v1/rpc/clear_administration_activity",
    "/rest/v1/rpc/academy_public_brand_links",
    "/rest/v1/rpc/academy_public_logo",
    "/rest/v1/rpc/academy_pwa_icon",
    "/rest/v1/rpc/course_evaluations",
    "/rest/v1/rpc/course_evaluation_comments",
    "/rest/v1/rpc/save_course_evaluation",
    "/rest/v1/rpc/clear_academy_pwa_icon",
    "/rest/v1/rpc/clear_academy_public_logo",
    "/rest/v1/rpc/save_academy_public_brand_links",
    "/rest/v1/rpc/academy_licence_receipt",
    "/rest/v1/rpc/course_class_options",
    "/rest/v1/rpc/set_course_class",
    "/rest/v1/rpc/course_chat_protection",
    "/rest/v1/rpc/set_course_chat_protection",
    "/rest/v1/rpc/get_mail_configuration",
    "/rest/v1/rpc/save_mail_configuration",
    "/rest/v1/rpc/queue_mail_connection_test",
    "/rest/v1/rpc/mail_delivery_failures",
    "/rest/v1/rpc/retry_course_mail_delivery",
    "/rest/v1/rpc/academy_create_organisation",
    "/rest/v1/rpc/academy_set_member_active",
    "/rest/v1/rpc/academy_personal_settings",
    "/rest/v1/rpc/academy_save_display_name",
    "/rest/v1/rpc/academy_save_appearance",
    "/rest/v1/rpc/academy_set_management",
    "/rest/v1/rpc/academy_member_roles",
    "/rest/v1/rpc/academy_set_member_role",
    "/rest/v1/rpc/manage_course_enrolment",
    "/rest/v1/rpc/academy_course_material_action",
    "/rest/v1/rpc/course_submissions",
    "/rest/v1/rpc/set_course_submissions",
    "/rest/v1/rpc/withdraw_course_submission",
    "/rest/v1/rpc/course_session_register",
    "/rest/v1/rpc/course_withdrawal_window",
    "/rest/v1/rpc/cancel_own_course_enrolment",
    "/rest/v1/rpc/attach_course_session_evidence",
    "/rest/v1/rpc/save_course_session_attendance",
    "/rest/v1/rpc/import_course_session_attendance",
    "/rest/v1/rpc/set_course_exam_required",
    "/rest/v1/rpc/course_exam_state",
    "/rest/v1/rpc/save_course_exam_schedule",
    "/rest/v1/rpc/submit_course_exam",
    "/rest/v1/rpc/save_course_exam_grades",
    "/rest/v1/rpc/published_course_exam_results",
    "/rest/v1/rpc/academy_student_exam_pdf_options",
    "/rest/v1/rpc/share_course_exam_pdf",
    "/rest/v1/rpc/remove_course_exam_pdf",
    "/rest/v1/rpc/academy_course_draft_options",
    "/rest/v1/rpc/academy_create_course_draft",
    "/rest/v1/rpc/academy_draft_schedule",
    "/rest/v1/rpc/academy_save_draft_schedule",
    "/rest/v1/rpc/academy_course_publication",
    "/rest/v1/rpc/academy_publish_course",
    "/rest/v1/rpc/academy_set_course_capacity",
    "/rest/v1/rpc/academy_learning_action",
    "/rest/v1/rpc/course_series_classes",
    "/rest/v1/rpc/plan_course_series",
    "/rest/v1/rpc/learning_programs",
    "/rest/v1/rpc/learning_program_class_progress",
    "/rest/v1/rpc/set_company_participant_class",
    "/rest/v1/rpc/save_learning_program",
    "/rest/v1/rpc/enrol_learning_program",
    "/rest/v1/rpc/start_learning_program_course",
    "/rest/v1/rpc/academy_timetable",
    "/rest/v1/rpc/notification_inbox",
    "/rest/v1/rpc/mark_notifications",
    "/rest/v1/rpc/delivery_preferences",
    "/rest/v1/rpc/save_delivery_preferences",
];

fn gate(name: &str, method: &str, headers: &Value) -> String {
    format!(
        "set local request.path={}; set local request.method={};\n    set local request.headers={}; select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(method),
        q(&headers.to_string()),
    )
}

fn configure(id: &str, release: &str, enabled: bool) -> String {
    format!(
        "select private.configure_academy_course_access({},{},{enabled})",
        q(id),
        q(release),
    )
}

fn contains_word(haystack: &str, word: &str) -> bool {
    let bytes = haystack.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(word) {
        let idx = start + rel;
        let end = idx + word.len();
        let left_ok = idx == 0 || !is_word(bytes[idx - 1]);
        let right_ok = end == bytes.len() || !is_word(bytes[end]);
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

async fn check_course_access(db: Arc<TestDatabase>, edition: &str) -> Result<(), qa::QaError> {
    let scripts_dir = qa::util::repo_root().join("scripts");
    for (fixture, endpoints) in FEATURE_FIXTURE_OPERATIONS {
        let source = std::fs::read_to_string(scripts_dir.join(fixture))?;
        for endpoint in *endpoints {
            assert!(
                contains_word(&source, endpoint),
                "{fixture} must exercise {endpoint}"
            );
        }
    }

    let feature_fixture_paths: BTreeSet<String> = FEATURE_FIXTURE_OPERATIONS
        .iter()
        .flat_map(|(_, endpoints)| endpoints.iter())
        .map(|endpoint| format!("/rest/v1/rpc/{endpoint}"))
        .collect();

    let installation = qa::util::random_uuid();
    let org = qa::util::random_uuid();
    let template = qa::util::random_uuid();
    let run = qa::util::random_uuid();
    let conflicting_run = qa::util::random_uuid();
    let admin = qa::util::random_uuid();
    let teacher = qa::util::random_uuid();
    let participant = qa::util::random_uuid();
    let guest = qa::util::random_uuid();
    let foreign = qa::util::random_uuid();
    let membership = qa::util::random_uuid();
    let company_contact = qa::util::random_uuid();

    let academy_validator = ContractValidator::academy();
    let paths = academy_validator.paths()?;
    for endpoint in &feature_fixture_paths {
        assert!(paths.contains_key(endpoint), "{endpoint}");
    }

    let mut response_schemas: BTreeMap<String, Value> = BTreeMap::new();
    for (path, operations) in paths {
        if path.starts_with(PORTAL_HTTP_ALIAS_PREFIX)
            || feature_fixture_paths.contains(path.as_str())
            || EXCLUDED_PATHS.contains(&path.as_str())
        {
            continue;
        }
        let operation = operations
            .get("get")
            .or_else(|| operations.get("post"))
            .ok_or_else(|| {
                qa::QaError::new(format!(
                    "Expected a documented SQL JSON response for {path}"
                ))
            })?;
        let mut schema = operation
            .get("responses")
            .and_then(|r| r.get("200"))
            .and_then(|r| r.get("content"))
            .and_then(|c| c.get("application/json"))
            .and_then(|j| j.get("schema"))
            .cloned()
            .ok_or_else(|| {
                qa::QaError::new(format!(
                    "Expected a documented SQL JSON response for {path}"
                ))
            })?;
        if path == "/rest/v1/rpc/installation_capabilities"
            && let Some(props) = schema.get_mut("properties").and_then(Value::as_object_mut)
        {
            props.insert(
                "installation_id".to_owned(),
                json!({ "const": installation }),
            );
            props.insert("edition".to_owned(), json!({ "const": edition }));
        }
        let endpoint_name = path
            .rsplit('/')
            .next()
            .ok_or_else(|| qa::QaError::new("Invalid RPC path"))?
            .to_owned();
        response_schemas.insert(endpoint_name, schema);
    }

    let tested_contracts: Arc<Mutex<BTreeSet<String>>> = Arc::new(Mutex::new(BTreeSet::new()));
    let check_response = {
        let response_schemas = response_schemas.clone();
        let tested_contracts = Arc::clone(&tested_contracts);
        move |endpoint: &str, payload: Value| -> Result<Value, qa::QaError> {
            let schema = response_schemas.get(endpoint).ok_or_else(|| {
                qa::QaError::new(format!("Missing response schema for {endpoint}"))
            })?;
            academy_validator
                .validate_against(schema, &payload)
                .map_err(|err| qa::QaError::new(format!("{endpoint} response: {err}")))?;
            tested_contracts
                .lock()
                .expect("tested_contracts lock")
                .insert(endpoint.to_owned());
            Ok(payload)
        }
    };

    let key = AcademyKeyPair::generate()?;
    let now = now_ms();
    let date = |days: i64| format_utc_millis(now + days * 86_400_000);
    let terms = AcademyTerms {
        installation_id: installation.clone(),
        edition: edition.to_owned(),
        release_commit: "ab".repeat(20),
        issued_at: date(-8)?,
        starts_at: date(-1)?,
        expires_at: date(20)?,
        grace_until: date(25)?,
        limits: AcademyLimits {
            seat_count: 20,
            storage_bytes: 20_000_000,
            api_requests_per_minute: 60,
        },
        modules: ["lms".to_owned()],
    };
    let signed = sign_academy_licence(&terms, &key.signing_key)?;
    let expected = AcademyExpected::from(&terms);
    let prep_opts = PrepareAcademyOptions {
        envelope: signed.clone(),
        public_key: key.verifying_key,
        expected: expected.clone(),
        now_ms: Some(now),
        first_administrator: None,
        release_pdf_brand: None,
    };
    let prepared = prepare_academy_installation(&db, &prep_opts).await?;
    assert_eq!(prepared.licence_status, "active");
    let prepared_json = serde_json::to_value(&prepared)?;

    let capability = || {
        let db = db.clone();
        let check_response = check_response.clone();
        async move {
            let raw = db
                .sql(&format!(
                    "begin;set local role anon;{}\n      select public.installation_capabilities();commit;",
                    gate("installation_capabilities", "GET", &json!({})),
                ))
                .await?;
            let parsed: Value = serde_json::from_str(&raw)?;
            check_response("installation_capabilities", parsed)
        }
    };
    assert_eq!(capability().await?, prepared_json);
    assert!(!prepared.customer_ready);
    assert_eq!(
        prepare_academy_installation(&db, &prep_opts).await?,
        prepared
    );

    // The provider still uses the ordinary migrated actor and scheduling tables.
    db.sql(&format!(
        "insert into auth.users(id,email,email_confirmed_at) values
      ({},'academy-admin@example.invalid',now()),
      ({},'academy-teacher@example.invalid',now()),
      ({},'academy-learner@example.invalid',now()),
      ({},'academy-guest@example.invalid',now()),
      ({},'academy-other-learner@example.invalid',now()),
      ({},'academy-company-contact@example.invalid',now());
    update public.profiles set display_name='Fictional instructor' where id={};
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'lecturer'),({},'participant'),
      ({},'guest'),({},'participant'),({},'client');
    insert into public.organisations(id,name) values({},'Fictional academy');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values({},{});
    insert into public.course_templates(id,title) values({},'Practical training');
    insert into public.course_runs(id,template_id,organisation_id)
      values({},{},{}),({},{},{});
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values({},now()+interval '1 day',now()+interval '25 hours'),
        ({},now()+interval '2 days',now()+interval '49 hours'),
        ({},now()+interval '1 day',now()+interval '26 hours');
    insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
    ) select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '2 days'
      from public.profiles where id={};
    insert into private.company_participant_memberships(
      organisation_id,user_id,status,link_request_id,invited_by,joined_at
    ) values({},{},'active',{},{},now());",
        q(&admin),
        q(&teacher),
        q(&participant),
        q(&guest),
        q(&foreign),
        q(&company_contact),
        q(&teacher),
        q(&admin),
        q(&teacher),
        q(&participant),
        q(&guest),
        q(&foreign),
        q(&company_contact),
        q(&org),
        q(&company_contact),
        q(&org),
        q(&template),
        q(&run),
        q(&template),
        q(&org),
        q(&conflicting_run),
        q(&template),
        q(&org),
        q(&run),
        q(&run),
        q(&conflicting_run),
        q(&membership),
        q(&org),
        q(&admin),
        q(&qa::util::random_uuid()),
        q(&participant),
        q(&org),
        q(&participant),
        q(&membership),
        q(&admin),
    ))
    .await?;

    let call = |who: &str, endpoint: &str, args: Vec<String>, method: &str| {
        let db = db.clone();
        let response_schemas = response_schemas.clone();
        let check_response = check_response.clone();
        let who = who.to_owned();
        let endpoint = endpoint.to_owned();
        let method = method.to_owned();
        async move {
            let quoted_args = args.iter().map(|a| q(a)).collect::<Vec<_>>().join(",");
            let value = db
                .actor(
                    &who,
                    &format!(
                        "{} select public.{endpoint}({quoted_args})",
                        gate(&endpoint, &method, &json!({})),
                    ),
                )
                .await?;
            if response_schemas.contains_key(endpoint.as_str()) {
                let scalar = matches!(
                    endpoint.as_str(),
                    "academy_ensure_course_chat"
                        | "send_course_chat_message"
                        | "send_course_chat_attachment"
                );
                let boolean = matches!(
                    endpoint.as_str(),
                    "portal_access" | "authenticator_settings_available" | "import_table_row"
                );
                if boolean {
                    assert!(value == "t" || value == "f", "expected t/f, got {value}");
                    check_response(&endpoint, Value::Bool(value == "t"))?;
                } else if scalar {
                    check_response(&endpoint, Value::String(value.clone()))?;
                } else {
                    let parsed: Value = serde_json::from_str(&value)?;
                    check_response(&endpoint, parsed)?;
                }
            }
            Ok::<String, qa::QaError>(value)
        }
    };

    let workspace = |who: &str, course: &str| {
        let fut = call(who, "course_workspace", vec![course.to_owned()], "GET");
        async move { Ok::<Value, qa::QaError>(serde_json::from_str(&fut.await?)?) }
    };
    let workspaces = |who: &str| {
        let fut = call(who, "my_course_workspaces", vec![], "POST");
        async move { Ok::<Value, qa::QaError>(serde_json::from_str(&fut.await?)?) }
    };
    let enrol = |who: &str, target: &str, status: &str| {
        call(
            who,
            "manage_course_enrolment",
            vec![run.clone(), target.to_owned(), status.to_owned()],
            "POST",
        )
    };
    let initial_link = "https://example.invalid/academy-room?code=fictional";
    let updated_link = "https://example.invalid/renewed-room";
    let meeting_write = |url: Option<&str>, version: i64, course: &str| {
        let url_sql = match url {
            None => "null".to_owned(),
            Some(u) => q(u),
        };
        format!(
            "select public.set_course_meeting_link({},{url_sql},{version})",
            q(course),
        )
    };
    let meeting = |who: &str, url: Option<&str>, version: i64, course: &str| {
        let db = db.clone();
        let check_response = check_response.clone();
        let who = who.to_owned();
        let stmt = format!(
            "{} {}",
            gate("set_course_meeting_link", "POST", &json!({})),
            meeting_write(url, version, course),
        );
        async move {
            let value = db.actor(&who, &stmt).await?;
            let parsed: Value = serde_json::from_str(&value)?;
            check_response("set_course_meeting_link", parsed)
        }
    };
    // Simulate direct RPC execution, independently of the HTTP pre-request hook.
    let direct_meeting = |who: &str, url: Option<&str>, version: i64| {
        let db = db.clone();
        let who = who.to_owned();
        let stmt = meeting_write(url, version, &run);
        async move { db.actor(&who, &stmt).await }
    };
    let initial_welcome = [
        "Bring your notebook",
        "Practise the basics",
        "Open the course workspace",
    ];
    let welcome = |who: &str, course: &str| {
        let fut = call(
            who,
            "course_welcome_content",
            vec![course.to_owned()],
            "GET",
        );
        async move { Ok::<Value, qa::QaError>(serde_json::from_str(&fut.await?)?) }
    };
    let publish_welcome = |who: &str, version: i64, content: [&str; 3], course: &str| {
        let args = vec![
            course.to_owned(),
            content[0].to_owned(),
            content[1].to_owned(),
            content[2].to_owned(),
            version.to_string(),
        ];
        let fut = call(who, "publish_course_welcome_content", args, "POST");
        async move { Ok::<Value, qa::QaError>(serde_json::from_str(&fut.await?)?) }
    };
    let direct_welcome = |who: &str, version: i64| {
        let db = db.clone();
        let who = who.to_owned();
        let version_str = version.to_string();
        let args = [
            run.as_str(),
            initial_welcome[0],
            initial_welcome[1],
            initial_welcome[2],
            version_str.as_str(),
        ]
        .iter()
        .map(|s| q(s))
        .collect::<Vec<_>>()
        .join(",");
        let stmt = format!("select public.publish_course_welcome_content({args})");
        async move { db.actor(&who, &stmt).await }
    };
    let rooms = |who: &str, course: &str| {
        let fut = call(who, "course_chat_rooms", vec![course.to_owned()], "GET");
        async move { Ok::<Value, qa::QaError>(serde_json::from_str(&fut.await?)?) }
    };
    let open_chat = |who: &str, course: &str| {
        call(
            who,
            "academy_ensure_course_chat",
            vec![course.to_owned()],
            "POST",
        )
    };
    let read_chat = |who: &str, room: &str| {
        let fut = call(who, "course_chat_messages", vec![room.to_owned()], "GET");
        async move { Ok::<Value, qa::QaError>(serde_json::from_str(&fut.await?)?) }
    };
    let post_chat = |who: &str, room: &str, text: &str, key: String| {
        call(
            who,
            "send_course_chat_message",
            vec![room.to_owned(), text.to_owned(), key],
            "POST",
        )
    };
    let marker = |who: &str, room: &str| {
        let db = db.clone();
        let who = who.to_owned();
        let stmt = format!(
            "select revision from public.course_chat_activity where room_id={}",
            q(room),
        );
        async move { db.actor(&who, &stmt).await }
    };

    let candidate_configuration = configure(&installation, &terms.release_commit, true);
    let err = db
        .actor(&admin, &candidate_configuration)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = db
        .sql(&format!("set role service_role;{candidate_configuration}"))
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = db
        .sql(&configure(
            &qa::util::random_uuid(),
            &terms.release_commit,
            true,
        ))
        .await
        .expect_err("expected 55000");
    assert!(err.matches("55000"), "{err}");
    let err = db
        .sql(&configure(&installation, &"ee".repeat(20), true))
        .await
        .expect_err("expected 55000");
    assert!(err.matches("55000"), "{err}");

    let err = workspace(&admin, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = enrol(&admin, &participant, "enrolled")
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = meeting(&admin, Some(initial_link), 0, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = direct_meeting(&admin, Some(initial_link), 0)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = welcome(&admin, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = rooms(&admin, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = open_chat(&admin, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = publish_welcome(&admin, 0, initial_welcome, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = direct_welcome(&admin, 0).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = db
        .actor(
            &admin,
            &format!(
                "select public.manage_course_enrolment({},{},'enrolled')",
                q(&run),
                q(&participant),
            ),
        )
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    let request_id = qa::util::random_uuid();
    let assign = |who: &str, course: &str, target: &str, id: String| {
        let fut = call(
            who,
            "academy_assign_course_instructor",
            vec![course.to_owned(), target.to_owned(), id],
            "POST",
        );
        async move { Ok::<Value, qa::QaError>(serde_json::from_str(&fut.await?)?) }
    };
    let err = assign(&admin, &run, &teacher, request_id.clone())
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    db.sql(&candidate_configuration).await?;
    db.sql(&candidate_configuration).await?;
    assert_eq!(
        db.sql_json("select public.installation_capabilities()")
            .await?,
        prepared_json
    );

    let assert_documented_gate = |grace: bool| {
        let db = db.clone();
        let admin = admin.clone();
        async move {
            for (path, operations) in ContractValidator::academy().paths()? {
                if !path.starts_with("/rest/v1/rpc/") {
                    continue;
                }
                let method = if operations.get("get").is_some() {
                    "GET"
                } else {
                    "POST"
                };
                let endpoint = path
                    .rsplit('/')
                    .next()
                    .ok_or_else(|| qa::QaError::new("invalid path"))?;
                let request = db.actor(&admin, &gate(endpoint, method, &json!({}))).await;
                let post_active = operations
                    .get("post")
                    .and_then(|p| p.get("x-portal-licence"))
                    .and_then(Value::as_str)
                    == Some("active");
                if grace && post_active {
                    let err = request.expect_err("expected 42501 in grace");
                    assert!(err.matches("42501"), "{err}");
                } else {
                    request?;
                }
            }
            Ok::<(), qa::QaError>(())
        }
    };
    assert_documented_gate(false).await?;

    let curriculum: Value = serde_json::from_str(
        &call(&admin, "course_content_studio", vec![run.clone()], "GET").await?,
    )?;
    assert_eq!(curriculum["published_version"], 0);
    let curriculum_draft: Value = serde_json::from_str(
        &call(
            &admin,
            "course_content_action",
            vec![
                run.clone(),
                "save_draft".to_owned(),
                json!({
                    "published_version": 0,
                    "draft_version": 0,
                    "content": { "modules": [] },
                })
                .to_string(),
            ],
            "POST",
        )
        .await?,
    )?;
    assert_eq!(curriculum_draft["draft_version"], 1);

    let err = workspaces(&guest).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    for role in ["anon", "service_role"] {
        let err = db
            .sql(&format!(
                "begin;set local role {role};{};commit;",
                gate("my_course_workspaces", "POST", &json!({})),
            ))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
    }
    for endpoint in [
        "set_company_premium",
        "company_premium_settings",
        "commission_report",
        "manual_assign_job",
        "cancel_job_assignment",
        "finance_earnings",
        "contract_records",
        "submit_invoice",
        "search_portal",
        "course_workspace_action",
        "repeat_client_request",
        "send_message",
        "reserve_course_chat_document",
        "edit_message",
        "company_course_webhook_subscribe",
        "account_me",
    ] {
        let err = db
            .actor(&admin, &gate(endpoint, "POST", &json!({})))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
    }
    for (path, method) in [
        ("/jobs", "GET"),
        ("/profiles", "GET"),
        ("/", "GET"),
        ("/rpc/course_workspace/", "GET"),
        ("/rpc/course_workspace", "PATCH"),
        ("/rpc/academy_assign_course_instructor", "GET"),
        ("/rpc/set_course_meeting_link", "GET"),
        ("/rpc/set_course_meeting_link", "HEAD"),
        ("/rpc/course_document_access", "GET"),
        ("/rpc/course_document_access", "HEAD"),
        ("/rpc/publish_course_welcome_content", "GET"),
        ("/rpc/publish_course_welcome_content", "HEAD"),
        ("/rpc/academy_ensure_course_chat", "GET"),
        ("/rpc/send_course_chat_message", "GET"),
        ("/rpc/send_course_chat_attachment", "GET"),
        ("/rpc/course_chat_attachment_access", "GET"),
        ("/course_chat_activity", "GET"),
        ("/messages", "GET"),
    ] {
        let err = db
            .actor(
                &admin,
                &format!(
                    "set local request.path={};set local request.method={};select public.require_portal_access()",
                    q(path),
                    q(method),
                ),
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
    }
    for header in ["accept-profile", "content-profile"] {
        let err = db
            .actor(
                &admin,
                &gate(
                    "course_workspace",
                    "POST",
                    &json!({ header: "graphql_public" }),
                ),
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
    }

    let err = assign(&teacher, &run, &teacher, request_id.clone())
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(
        assign(&admin, &run, &participant, request_id.clone()).await?["status"],
        "not_eligible"
    );

    let private_event = qa::util::random_uuid();
    let unavailable = qa::util::random_uuid();
    db.sql(&format!(
        "insert into public.personal_events(id,user_id,title,starts_at,ends_at)
    select {},{},'Confidential fixture appointment',starts_at,ends_at
    from public.course_sessions where course_run_id={} order by starts_at limit 1",
        q(&private_event),
        q(&teacher),
        q(&run),
    ))
    .await?;
    assert_eq!(
        assign(&admin, &run, &teacher, qa::util::random_uuid()).await?,
        json!({ "status": "conflict" })
    );
    db.sql(&format!(
        "delete from public.personal_events where id={};
    insert into public.lecturer_availability(id,user_id,kind,starts_at,ends_at)
    select {},{},'unavailable',starts_at,ends_at
    from public.course_sessions where course_run_id={} order by starts_at limit 1",
        q(&private_event),
        q(&unavailable),
        q(&teacher),
        q(&run),
    ))
    .await?;
    assert_eq!(
        assign(&admin, &run, &teacher, qa::util::random_uuid()).await?,
        json!({ "status": "conflict" })
    );
    assert_eq!(db.sql("select count(*) from public.jobs").await?, "0");
    db.sql(&format!(
        "delete from public.lecturer_availability where id={};
    insert into public.personal_events(id,user_id,title,starts_at,ends_at)
    select {},{},'Adjacent fictional appointment',ends_at,ends_at+interval '10 minutes'
    from public.course_sessions where course_run_id={} order by ends_at desc limit 1;
    create or replace function private.lecturer_job_quote(p_user_id uuid,p_job_id uuid)
    returns jsonb language plpgsql stable security definer set search_path='' as $$
    begin raise exception 'Academy instructor assignment reached commercial pricing'; end;
    $$;
    create or replace function private.current_contract_for_interval(p_user_id uuid,p_starts_at timestamptz,p_ends_at timestamptz)
    returns uuid language plpgsql stable security definer set search_path='' as $$
    begin raise exception 'Academy instructor assignment reached commercial contracts'; end;
    $$;",
        q(&unavailable),
        q(&private_event),
        q(&teacher),
        q(&run),
    ))
    .await?;

    let candidates: Value = serde_json::from_str(
        &call(
            &admin,
            "academy_course_instructor_candidates",
            vec![run.clone(), "fictional".to_owned()],
            "GET",
        )
        .await?,
    )?;
    assert_eq!(
        candidates,
        json!([{ "id": teacher, "name": "Fictional instructor", "assignment_id": null }])
    );
    assert_eq!(
        db.sql(&format!(
            "select private.company_premium_enabled({})",
            q(&org)
        ))
        .await?,
        "f"
    );
    assert_eq!(call(&admin, "portal_access", vec![], "POST").await?, "t");
    assert_eq!(
        call(&admin, "authenticator_settings_available", vec![], "POST").await?,
        "f"
    );
    let entitlement: Value = serde_json::from_str(
        &call(
            &admin,
            "course_workspace_entitlement",
            vec![run.clone()],
            "POST",
        )
        .await?,
    )?;
    assert_eq!(entitlement, json!({ "lms_enabled": true }));
    let admin_view = workspace(&admin, &run).await?;
    assert_eq!(admin_view["lms_enabled"], true);
    let search_res: Value = serde_json::from_str(
        &call(
            &admin,
            "search_course_materials",
            vec![
                run.clone(),
                "".to_owned(),
                "material".to_owned(),
                "0".to_owned(),
            ],
            "POST",
        )
        .await?,
    )?;
    assert_eq!(search_res, json!([]));
    call(&admin, "learning_analytics_access", vec![], "POST").await?;
    call(
        &admin,
        "learning_analytics_report",
        vec![
            "staff".to_owned(),
            date(-7)?[..10].to_owned(),
            date(30)?[..10].to_owned(),
        ],
        "POST",
    )
    .await?;
    // The documented rating report passes the same gate and response schema as
    // other Academy reads. The fixture has no completed courses to include yet.
    let rating_overview: Value = serde_json::from_str(
        &call(
            &admin,
            "course_instructor_rating_overview",
            vec![org.clone()],
            "POST",
        )
        .await?,
    )?;
    assert_eq!(rating_overview, json!([]));
    let err = call(
        &participant,
        "course_instructor_rating_overview",
        vec![org.clone()],
        "POST",
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    assert_eq!(
        admin_view["meeting_link"],
        json!({
            "url": null,
            "can_edit": true,
            "version": 0,
        })
    );
    assert_eq!(rooms(&admin, &run).await?, json!([]));
    let err = open_chat(&teacher, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = open_chat(&participant, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    let (room, replayed_room) = tokio::try_join!(open_chat(&admin, &run), open_chat(&admin, &run))?;
    assert!(
        qa::contracts::ecma_regex_matches("^[0-9a-f-]{36}$", &room)?,
        "expected uuid room, got {room}"
    );
    assert_eq!(replayed_room, room);
    assert_eq!(
        rooms(&admin, &run).await?,
        json!([{ "id": room, "title": "Practical training", "can_post": true }])
    );
    assert_eq!(
        db.sql(&format!(
            "select count(*) from public.audit_events
    where resource_id={} and action='course.chat.opened'",
            q(&room),
        ))
        .await?,
        "1"
    );

    let err = read_chat(&teacher, &room)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = post_chat(
        &participant,
        &room,
        "Before enrolment",
        qa::util::random_uuid(),
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = meeting(&teacher, Some(initial_link), 0, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = workspace(&teacher, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = publish_welcome(&teacher, 0, initial_welcome, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = welcome(&participant, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = workspace(&participant, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = enrol(&teacher, &participant, "enrolled")
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = enrol(&admin, &foreign, "enrolled")
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    let enrolment_candidates: Value = serde_json::from_str(
        &call(
            &admin,
            "course_enrolment_candidates",
            vec![run.clone()],
            "GET",
        )
        .await?,
    )?;
    let candidate_ids: Vec<&str> = enrolment_candidates
        .as_array()
        .expect("candidates array")
        .iter()
        .map(|entry| entry["user_id"].as_str().expect("user_id str"))
        .collect();
    assert_eq!(candidate_ids, vec![participant.as_str()]);

    let participant_id = db
        .sql(&format!(
            "select luminovia_user_id from public.profiles where id={}",
            q(&participant),
        ))
        .await?;
    let import_args = vec![
        qa::util::random_uuid(),
        "enrolment".to_owned(),
        run.clone(),
        json!({ "id": participant_id }).to_string(),
    ];
    assert_eq!(
        call(&admin, "import_table_row", import_args.clone(), "POST").await?,
        "t"
    );
    assert_eq!(
        call(&admin, "import_table_row", import_args, "POST").await?,
        "t"
    );

    let participant_view = workspace(&participant, &run).await?;
    assert_eq!(participant_view["access"]["learner"], true);
    assert_eq!(participant_view["access"]["staff"], false);
    assert_eq!(participant_view["roster"], json!([]));
    assert_eq!(participant_view["repeat_request"], Value::Null);
    assert_eq!(participant_view["meeting_link"]["can_edit"], false);
    let participant_rooms: Vec<String> = rooms(&participant, &run)
        .await?
        .as_array()
        .expect("rooms array")
        .iter()
        .map(|r| r["id"].as_str().expect("id str").to_owned())
        .collect();
    assert_eq!(participant_rooms, vec![room.clone()]);
    assert_eq!(read_chat(&participant, &room).await?, json!([]));
    let err = read_chat(&foreign, &room)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    let message_key = qa::util::random_uuid();
    let message = post_chat(
        &participant,
        &room,
        "Fictional welcome",
        message_key.clone(),
    )
    .await?;
    assert_eq!(
        post_chat(
            &participant,
            &room,
            "Fictional welcome",
            message_key.clone()
        )
        .await?,
        message
    );
    let err = post_chat(&participant, &room, "Different text", message_key)
        .await
        .expect_err("expected 22023");
    assert!(err.matches("22023"), "{err}");
    let first_marker = marker(&participant, &room).await?;
    assert!(
        qa::contracts::ecma_regex_matches("^[0-9a-f-]{36}$", &first_marker)?,
        "expected uuid marker, got {first_marker}"
    );
    assert_eq!(marker(&foreign, &room).await?, "");
    assert_eq!(
        db.actor(
            &participant,
            &format!(
                "select count(*) from public.messages where id={}",
                q(&message)
            ),
        )
        .await?,
        "0"
    );
    let history = read_chat(&admin, &room).await?;
    let history_arr = history.as_array().expect("history array");
    assert_eq!(history_arr.len(), 1);
    assert_eq!(history_arr[0]["id"], message);
    assert_eq!(history_arr[0]["body"], "Fictional welcome");
    assert_eq!(history_arr[0]["attachment"], Value::Null);

    let chat_payload = "Fictional exercise for the course chat";
    let digest = qa::util::sha256_hex(chat_payload.as_bytes());
    let private_room = qa::util::random_uuid();
    let nonmember_admin = qa::util::random_uuid();
    db.sql(&format!(
        "insert into public.chat_rooms(id,kind,dm_key) values({},'dm',{});
    insert into public.chat_members(room_id,user_id) values({},{});
    insert into auth.users(id,email,email_confirmed_at) values({},'outside-course-admin@example.invalid',now());
    insert into public.user_roles(user_id,role) values({},'admin')",
        q(&private_room),
        q(&qa::util::random_uuid()),
        q(&private_room),
        q(&participant),
        q(&nonmember_admin),
        q(&nonmember_admin),
    ))
    .await?;

    let reserve = |who: &str, target: &str, request: String, hash: &str| {
        let fut = call(
            who,
            "reserve_academy_course_chat_file",
            vec![
                target.to_owned(),
                "exercise.txt".to_owned(),
                "text/plain".to_owned(),
                chat_payload.len().to_string(),
                request,
                hash.to_owned(),
            ],
            "POST",
        );
        async move { Ok::<Value, qa::QaError>(serde_json::from_str(&fut.await?)?) }
    };
    let status = |who: &str, draft: &Value| {
        let doc_id = draft["document_id"]
            .as_str()
            .expect("document_id")
            .to_owned();
        let ver_id = draft["version_id"].as_str().expect("version_id").to_owned();
        let fut = call(
            who,
            "course_chat_upload_status",
            vec![room.clone(), doc_id, ver_id],
            "POST",
        );
        async move {
            let value = fut.await?;
            if value.is_empty() {
                Ok::<Value, qa::QaError>(Value::Null)
            } else {
                Ok(serde_json::from_str(&value)?)
            }
        }
    };
    let scan = |draft: &Value,
                action: &str,
                lease: Option<&str>,
                hash: Option<&str>,
                scanner: Option<&str>| {
        let doc_id = draft["document_id"].as_str().expect("document_id");
        let ver_id = draft["version_id"].as_str().expect("version_id");
        let entries = [
            Some(doc_id),
            Some(ver_id),
            Some(action),
            lease,
            hash,
            scanner,
        ]
        .iter()
        .map(|entry| match entry {
            None => "null".to_owned(),
            Some(v) => q(v),
        })
        .collect::<Vec<_>>()
        .join(",");
        let stmt = format!(
            "begin;set local role service_role;{}select public.academy_course_material_scan({entries});commit;",
            gate("academy_course_material_scan", "POST", &json!({})),
        );
        let db = db.clone();
        async move { db.sql(&stmt).await }
    };
    let send_attachment = |who: &str, draft: &Value, request: String| {
        let doc_id = draft["document_id"]
            .as_str()
            .expect("document_id")
            .to_owned();
        let ver_id = draft["version_id"].as_str().expect("version_id").to_owned();
        call(
            who,
            "send_course_chat_attachment",
            vec![room.clone(), String::new(), request, doc_id, ver_id],
            "POST",
        )
    };
    let get_attachment = |who: &str, msg_id: &str, version_id: &str, override_flag: bool| {
        let db = db.clone();
        let who = who.to_owned();
        let override_sql = if override_flag {
            format!("{},'Fictional inspection'", q(&org))
        } else {
            "null,null".to_owned()
        };
        let stmt = format!(
            "{}select public.course_chat_attachment_access({},{},{override_sql})",
            gate("course_chat_attachment_access", "POST", &json!({})),
            q(msg_id),
            q(version_id),
        );
        async move {
            let raw = db.actor(&who, &stmt).await?;
            Ok::<Value, qa::QaError>(serde_json::from_str(&raw)?)
        }
    };

    let err = reserve(
        &participant,
        &private_room,
        qa::util::random_uuid(),
        &digest,
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = reserve(&foreign, &room, qa::util::random_uuid(), &digest)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = reserve(&nonmember_admin, &room, qa::util::random_uuid(), &digest)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    let upload_request = qa::util::random_uuid();
    let draft = reserve(&participant, &room, upload_request.clone(), &digest).await?;
    assert_eq!(
        reserve(&participant, &room, upload_request.clone(), &digest).await?,
        draft
    );
    let err = reserve(&participant, &room, upload_request, &"c".repeat(64))
        .await
        .expect_err("expected PT409");
    assert!(err.matches("PT409"), "{err}");
    assert_eq!(
        status(&participant, &draft).await?["document"]["status"],
        "quarantined"
    );
    assert_eq!(status(&admin, &draft).await?, Value::Null);
    let err = send_attachment(&participant, &draft, qa::util::random_uuid())
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = scan(&draft, "begin", None, Some(&"c".repeat(64)), None)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let scan_lease = scan(&draft, "begin", None, Some(&digest), None).await?;
    enrol(&admin, &participant, "removed").await?;
    assert_eq!(status(&participant, &draft).await?, Value::Null);
    let err = scan(
        &draft,
        "clean",
        Some(&scan_lease),
        Some(&digest),
        Some("Luminovia file format validation v1"),
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    scan(&draft, "end", Some(&scan_lease), None, None).await?;
    enrol(&admin, &participant, "enrolled").await?;
    let fresh_lease = scan(&draft, "begin", None, Some(&digest), None).await?;
    scan(
        &draft,
        "clean",
        Some(&fresh_lease),
        Some(&digest),
        Some("Luminovia file format validation v1"),
    )
    .await?;
    scan(&draft, "end", Some(&fresh_lease), None, None).await?;
    assert_eq!(
        status(&participant, &draft).await?["document"]["current_version_id"],
        draft["version_id"]
    );
    let attachments: Vec<Value> = read_chat(&admin, &room)
        .await?
        .as_array()
        .expect("chat array")
        .iter()
        .map(|item| item["attachment"].clone())
        .collect();
    assert_eq!(attachments, vec![Value::Null]);

    let err = send_attachment(&admin, &draft, qa::util::random_uuid())
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let mut bad_draft = draft.clone();
    bad_draft["version_id"] = Value::String(qa::util::random_uuid());
    let err = send_attachment(&participant, &bad_draft, qa::util::random_uuid())
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    let attachment_request = qa::util::random_uuid();
    let attachment_message =
        send_attachment(&participant, &draft, attachment_request.clone()).await?;
    assert_eq!(
        send_attachment(&participant, &draft, attachment_request).await?,
        attachment_message
    );
    let room_messages = read_chat(&admin, &room).await?;
    let chat_message = room_messages
        .as_array()
        .expect("chat array")
        .iter()
        .find(|item| item["id"] == attachment_message)
        .expect("attachment message present");
    assert_eq!(chat_message["body"], "");
    assert_eq!(
        chat_message["attachment"],
        json!({
            "version_id": draft["version_id"],
            "name": "exercise.txt",
            "size_bytes": chat_payload.len(),
        })
    );
    let draft_version_id = draft["version_id"].as_str().expect("version_id");
    assert_eq!(
        get_attachment(&admin, &attachment_message, draft_version_id, false).await?["sha256"],
        digest
    );
    assert_eq!(
        get_attachment(&participant, &attachment_message, draft_version_id, false).await?["version_id"],
        draft["version_id"]
    );
    let err = get_attachment(&admin, &attachment_message, draft_version_id, true)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = get_attachment(
        &nonmember_admin,
        &attachment_message,
        draft_version_id,
        false,
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = get_attachment(
        &nonmember_admin,
        &attachment_message,
        draft_version_id,
        true,
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = get_attachment(&foreign, &attachment_message, draft_version_id, false)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = get_attachment(
        &participant,
        &attachment_message,
        &qa::util::random_uuid(),
        false,
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = get_attachment(&participant, &message, draft_version_id, false)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(
        db.actor(
            &participant,
            &format!(
                "select count(*) from public.documents where id={}",
                q(draft["document_id"].as_str().expect("document_id")),
            ),
        )
        .await?,
        "0"
    );

    let err = meeting(&participant, Some(initial_link), 0, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = meeting(&foreign, Some(initial_link), 0, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(
        welcome(&participant, &run).await?,
        json!({
            "version": 0,
            "description": "",
            "objectives": "",
            "joining_instructions": "",
            "heading": "",
            "welcome_message": "",
            "schedule_information": "",
            "contact_instructions": "",
            "protect_instructions": false,
            "attachment_ids": [],
            "published_at": null,
        })
    );
    let err = welcome(&foreign, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = publish_welcome(&participant, 0, initial_welcome, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let long_welcome_text = "x".repeat(4001);
    let err = publish_welcome(&admin, 0, [long_welcome_text.as_str(), "", ""], &run)
        .await
        .expect_err("expected 22023");
    assert!(err.matches("22023"), "{err}");
    let err = meeting(&admin, Some("http://example.invalid"), 0, &run)
        .await
        .expect_err("expected 22023");
    assert!(err.matches("22023"), "{err}");

    let participant_workspaces: Vec<String> = workspaces(&participant)
        .await?
        .as_array()
        .expect("workspaces array")
        .iter()
        .map(|w| w["id"].as_str().expect("id str").to_owned())
        .collect();
    assert_eq!(participant_workspaces, vec![run.clone()]);
    assert_eq!(workspaces(&foreign).await?, json!([]));
    let err = workspace(&participant, &conflicting_run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = call(&participant, "course_enrolments", vec![run.clone()], "GET")
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let enrolments_val: Value =
        serde_json::from_str(&call(&admin, "course_enrolments", vec![run.clone()], "GET").await?)?;
    let enrolment_user_ids: Vec<&str> = enrolments_val
        .as_array()
        .expect("enrolments array")
        .iter()
        .map(|entry| entry["user_id"].as_str().expect("user_id str"))
        .collect();
    assert_eq!(enrolment_user_ids, vec![participant.as_str()]);

    enrol(&admin, &participant, "removed").await?;
    let err = workspace(&participant, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = read_chat(&participant, &room)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = post_chat(
        &participant,
        &room,
        "After removal",
        qa::util::random_uuid(),
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = get_attachment(&participant, &attachment_message, draft_version_id, false)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(marker(&participant, &room).await?, "");

    enrol(&admin, &participant, "enrolled").await?;
    let result = assign(&admin, &run, &teacher, request_id.clone()).await?;
    assert_eq!(result["status"], "confirmed");
    assert_eq!(workspace(&teacher, &run).await?["access"]["teacher"], true);
    assert_eq!(rooms(&teacher, &run).await?[0]["can_post"], true);
    let teacher_message = post_chat(
        &teacher,
        &room,
        "Fictional instructor message",
        qa::util::random_uuid(),
    )
    .await?;
    assert_ne!(marker(&participant, &room).await?, first_marker);
    let participant_chat = read_chat(&participant, &room).await?;
    assert_eq!(
        participant_chat
            .as_array()
            .expect("chat array")
            .last()
            .expect("non-empty chat")["id"],
        teacher_message
    );
    let err = read_chat(&guest, &room).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    let err = publish_welcome(&teacher, 0, initial_welcome, &conflicting_run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let welcome_v1 = publish_welcome(&teacher, 0, initial_welcome, &run).await?;
    assert_eq!(welcome(&participant, &run).await?, welcome_v1);
    let mut welcome_keys: Vec<&str> = welcome_v1
        .as_object()
        .expect("welcome object")
        .keys()
        .map(String::as_str)
        .collect();
    welcome_keys.sort_unstable();
    assert_eq!(
        welcome_keys,
        [
            "attachment_ids",
            "contact_instructions",
            "description",
            "heading",
            "joining_instructions",
            "objectives",
            "protect_instructions",
            "published_at",
            "schedule_information",
            "version",
            "welcome_message",
        ]
    );
    assert_eq!(welcome_v1["version"], 1);
    assert_eq!(welcome_v1["joining_instructions"], initial_welcome[2]);

    let (rev_a, rev_b) = tokio::join!(
        publish_welcome(&teacher, 1, ["Read chapter one", "", ""], &run),
        publish_welcome(&admin, 1, ["Read chapter two", "", ""], &run),
    );
    let concurrent_revisions = [rev_a, rev_b];
    assert_eq!(concurrent_revisions.iter().filter(|r| r.is_ok()).count(), 1);
    let stale_revision = concurrent_revisions
        .iter()
        .find_map(|r| r.as_ref().err())
        .expect("expected stale revision error");
    assert!(stale_revision.matches("PT409"), "{stale_revision}");
    let current_welcome = welcome(&participant, &run).await?;
    assert_eq!(current_welcome["version"], 2);

    let roster_summary: Value = serde_json::from_str(
        &call(
            &teacher,
            "course_attendance_summary",
            vec![run.clone()],
            "POST",
        )
        .await?,
    )?;
    assert!(
        roster_summary["rows"]
            .as_array()
            .expect("rows array")
            .iter()
            .any(|row| row["user_id"] == participant)
    );
    assert_eq!(
        workspace(&company_contact, &run).await?["meeting_link"]["can_edit"],
        true
    );
    assert_eq!(
        meeting(&company_contact, Some(initial_link), 0, &run).await?,
        json!({
            "url": initial_link,
            "version": 1,
            "can_edit": true,
            "company_platform": false,
        })
    );
    assert_eq!(
        workspace(&participant, &run).await?["meeting_link"],
        json!({
            "url": initial_link,
            "version": 1,
            "can_edit": false,
        })
    );
    let err = meeting(&teacher, Some(updated_link), 0, &run)
        .await
        .expect_err("expected PT409");
    assert!(err.matches("PT409"), "{err}");
    let err = meeting(&teacher, Some(updated_link), 0, &conflicting_run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(
        meeting(&admin, Some(updated_link), 1, &run).await?,
        json!({
            "url": updated_link,
            "version": 2,
            "can_edit": true,
            "company_platform": false,
        })
    );
    let teacher_workspaces: Vec<String> = workspaces(&teacher)
        .await?
        .as_array()
        .expect("workspaces array")
        .iter()
        .map(|w| w["id"].as_str().expect("id str").to_owned())
        .collect();
    assert_eq!(teacher_workspaces, vec![run.clone()]);
    let err = workspace(&teacher, &conflicting_run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    assert_eq!(
        assign(&admin, &run, &teacher, request_id.clone()).await?,
        result
    );
    assert_eq!(
        assign(&admin, &conflicting_run, &teacher, request_id.clone()).await?["status"],
        "idempotency_conflict"
    );
    assert_eq!(
        assign(&admin, &conflicting_run, &teacher, qa::util::random_uuid()).await?["status"],
        "conflict"
    );
    assert_eq!(
        db.sql("select count(*) from public.jobs where status='filled'")
            .await?,
        "1"
    );
    assert_eq!(
        db.sql("select count(*) from public.jobs where status='published'")
            .await?,
        "0"
    );
    assert_eq!(
        db.sql("select count(*) from public.assignment_sessions")
            .await?,
        "2"
    );
    assert_eq!(
        db.sql("select count(*) from private.claim_revenue_ledger")
            .await?,
        "0"
    );
    assert_eq!(
        db.sql("select count(*) from private.job_commission_offers")
            .await?,
        "0"
    );
    assert_eq!(
        db.sql("select count(*) from public.chat_rooms where kind='lecturer_course'")
            .await?,
        "0"
    );
    let result_claim_id = result["claim_id"]
        .as_str()
        .expect("claim_id string")
        .to_owned();
    assert_eq!(
        db.sql(&format!(
            "select count(*) from public.job_claims where id={} and contract_id is null and amount=0 and total_amount=0",
            q(&result_claim_id),
        ))
        .await?,
        "1"
    );

    let release_key = qa::util::random_uuid();
    let release = |who: &str, course: &str, request: &str, reason: &str| {
        let fut = call(
            who,
            "academy_release_course_instructor",
            vec![
                course.to_owned(),
                result_claim_id.clone(),
                reason.to_owned(),
                request.to_owned(),
            ],
            "POST",
        );
        async move { Ok::<Value, qa::QaError>(serde_json::from_str(&fut.await?)?) }
    };
    // Academy allocations use their own audit receipts. Only a course manager
    // sees the sanitized confirmation and release for this exact course.
    let instructor_timeline = |who: &str, course: &str| {
        let db = db.clone();
        let who = who.to_owned();
        let stmt = format!(
            "{}\n      select public.course_timeline({});",
            gate("course_timeline", "GET", &json!({})),
            q(course),
        );
        async move {
            let raw = db.actor(&who, &stmt).await?;
            let items: Vec<Value> = serde_json::from_str(&raw)?;
            Ok::<Vec<Value>, qa::QaError>(
                items
                    .into_iter()
                    .filter(|item| {
                        item["kind"]
                            .as_str()
                            .is_some_and(|k| k.starts_with("instructor_"))
                    })
                    .collect(),
            )
        }
    };

    let timeline_kinds: Vec<String> = instructor_timeline(&admin, &run)
        .await?
        .into_iter()
        .map(|item| item["kind"].as_str().expect("kind str").to_owned())
        .collect();
    assert_eq!(timeline_kinds, vec!["instructor_confirmed"]);
    assert!(
        instructor_timeline(&admin, &conflicting_run)
            .await?
            .is_empty()
    );
    assert!(instructor_timeline(&teacher, &run).await?.is_empty());

    let err = release(&teacher, &run, &release_key, "Fictional scheduling change")
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = release(
        &admin,
        &conflicting_run,
        &release_key,
        "Fictional scheduling change",
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(
        release(&admin, &run, &release_key, "Fictional scheduling change").await?,
        json!({
            "status": "cancelled",
            "claim_id": result_claim_id,
        })
    );

    let instructor_history = instructor_timeline(&admin, &run).await?;
    let history_kinds: Vec<&str> = instructor_history
        .iter()
        .map(|item| item["kind"].as_str().expect("kind str"))
        .collect();
    assert_eq!(
        history_kinds,
        vec!["instructor_confirmed", "instructor_released"]
    );
    assert!(instructor_history.iter().all(|event| {
        let mut keys: Vec<&str> = event
            .as_object()
            .map(|obj| obj.keys().map(String::as_str).collect())
            .unwrap_or_default();
        keys.sort_unstable();
        keys == ["at", "id", "kind"]
    }));
    let err = release(&admin, &run, &release_key, "Changed fictional reason")
        .await
        .expect_err("expected 22023");
    assert!(err.matches("22023"), "{err}");
    assert_eq!(
        db.sql(&format!(
            "select count(*) from private.academy_instructor_release_requests
      where claim_id={} and request_id={}",
            q(&result_claim_id),
            q(&release_key),
        ))
        .await?,
        "1"
    );
    assert_eq!(
        db.sql(&format!(
            "select count(*) from private.job_lifecycle_requests where result={}",
            q(&result_claim_id),
        ))
        .await?,
        "0"
    );
    assert_eq!(
        db.sql(&format!(
            "select count(*) from public.claim_events where claim_id={}",
            q(&result_claim_id),
        ))
        .await?,
        "0"
    );
    assert_eq!(
        db.sql(&format!(
            "select count(*) from public.notifications where
      (resource_id={} or resource_id=(select job_id from public.job_claims where id={}))
      and kind in ('claim_confirmed','claim_cancelled','job_matching','job_reopened')",
            q(&result_claim_id),
            q(&result_claim_id),
        ))
        .await?,
        "0"
    );
    assert_eq!(
        db.sql_json(&format!(
            "select jsonb_agg(action order by action) from public.audit_events
      where resource_id={}",
            q(&result_claim_id),
        ))
        .await?,
        json!(["academy.instructor.assigned", "academy.instructor.released"])
    );
    assert_eq!(
        db.sql(&format!(
            "select count(*) from public.chat_members
      where room_id={} and user_id={} and removed_at is not null",
            q(&room),
            q(&teacher),
        ))
        .await?,
        "1"
    );
    assert_eq!(
        release(&admin, &run, &release_key, "Fictional scheduling change").await?,
        json!({
            "status": "cancelled",
            "claim_id": result_claim_id,
        })
    );
    let err = workspace(&teacher, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = meeting(&teacher, Some(initial_link), 2, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(workspaces(&teacher).await?, json!([]));
    assert_eq!(
        db.sql("select count(*) from public.jobs where status='archived'")
            .await?,
        "1"
    );
    assert_eq!(
        db.sql("select count(*) from public.jobs where status='published'")
            .await?,
        "0"
    );
    assert_eq!(
        db.sql("select count(*) from public.assignment_sessions where released_at is not null")
            .await?,
        "2"
    );
    assert_eq!(
        assign(&admin, &run, &teacher, request_id.clone()).await?,
        json!({
            "status": "cancelled",
            "claim_id": result_claim_id,
        })
    );
    assert_eq!(
        assign(&admin, &run, &teacher, qa::util::random_uuid()).await?["status"],
        "confirmed"
    );

    let renew = |renewal: AcademyTerms| {
        let db = db.clone();
        async move {
            let wire = serde_json::to_string(&renewal)?;
            db.sql(&format!(
                "select private.apply_verified_installation_licence({}::jsonb)",
                q(&wire),
            ))
            .await
        }
    };
    // Apply successively issued fixtures, exercising the actual release binding.
    let next_release = "11".repeat(20);
    let mut r1 = terms.clone();
    r1.release_commit = next_release.clone();
    r1.issued_at = date(-7)?;
    renew(r1).await?;

    let err = workspaces(&admin).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = direct_meeting(&admin, Some(initial_link), 2)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    db.sql(&configure(&installation, &next_release, true))
        .await?;
    db.sql(&configure(&installation, &terms.release_commit, false))
        .await?;
    assert_eq!(
        workspace(&participant, &run).await?["access"]["learner"],
        true
    );

    let mut r2 = terms.clone();
    r2.release_commit = next_release.clone();
    r2.issued_at = date(-6)?;
    r2.starts_at = date(-5)?;
    r2.expires_at = date(-2)?;
    renew(r2).await?;

    assert_documented_gate(true).await?;
    assert_eq!(
        workspace(&participant, &run).await?["access"]["learner"],
        true
    );
    assert_eq!(
        workspace(&teacher, &run).await?["meeting_link"],
        json!({
            "url": updated_link,
            "version": 2,
            "can_edit": false,
        })
    );
    let err = meeting(&admin, None, 2, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(welcome(&participant, &run).await?, current_welcome);
    let err = publish_welcome(&admin, 2, initial_welcome, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(rooms(&participant, &run).await?[0]["can_post"], false);
    assert_eq!(
        read_chat(&participant, &room)
            .await?
            .as_array()
            .expect("chat array")
            .len(),
        3
    );
    assert_eq!(
        get_attachment(&participant, &attachment_message, draft_version_id, false).await?["sha256"],
        digest
    );
    let err = reserve(&participant, &room, qa::util::random_uuid(), &digest)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = send_attachment(&participant, &draft, qa::util::random_uuid())
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = post_chat(
        &participant,
        &room,
        "Read-only grace",
        qa::util::random_uuid(),
    )
    .await
    .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = db
        .actor(
            &participant,
            &format!(
                "select public.send_message({},'Raw send',{})",
                q(&room),
                q(&qa::util::random_uuid()),
            ),
        )
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_ne!(marker(&participant, &room).await?, "");

    let err = direct_welcome(&teacher, 2)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = direct_meeting(&teacher, None, 2)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = assign(&admin, &run, &teacher, request_id.clone())
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = enrol(&admin, &participant, "removed")
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = db
        .sql(&configure(&installation, &next_release, true))
        .await
        .expect_err("expected 55000");
    assert!(err.matches("55000"), "{err}");
    let err = db
        .actor(
            &admin,
            &format!(
                "select public.manage_course_enrolment({},{},'removed')",
                q(&run),
                q(&participant),
            ),
        )
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");

    let mut r3 = terms.clone();
    r3.release_commit = next_release.clone();
    r3.issued_at = date(-5)?;
    r3.starts_at = date(-4)?;
    r3.expires_at = date(-2)?;
    r3.grace_until = date(-1)?;
    renew(r3).await?;

    let err = workspaces(&participant).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = workspace(&admin, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = direct_meeting(&admin, None, 2)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = welcome(&participant, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = rooms(&participant, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = read_chat(&participant, &room)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    let err = get_attachment(&participant, &attachment_message, draft_version_id, false)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(marker(&participant, &room).await?, "");
    assert_eq!(
        db.sql(&format!(
            "select count(*) from public.messages where room_id={}",
            q(&room),
        ))
        .await?,
        "3"
    );

    assert_eq!(
        db.sql(&format!(
            "select count(*) from private.course_welcome_revisions where course_run_id={}",
            q(&run),
        ))
        .await?,
        "2"
    );
    assert_eq!(
        db.sql(&format!(
            "select url from private.course_meeting_links where course_run_id={}",
            q(&run),
        ))
        .await?,
        updated_link
    );
    assert_eq!(
        db.sql("select count(*) from public.course_enrolments where status='enrolled'")
            .await?,
        "1"
    );
    assert_eq!(
        db.sql("select count(*) from private.academy_course_instructors where released_at is null")
            .await?,
        "1"
    );

    let mut r4 = terms.clone();
    r4.release_commit = next_release.clone();
    r4.issued_at = date(-4)?;
    renew(r4).await?;

    assert_eq!(welcome(&participant, &run).await?, current_welcome);
    assert_eq!(
        workspace(&participant, &run).await?["access"]["learner"],
        true
    );
    assert_eq!(
        meeting(&admin, None, 2, &run).await?,
        json!({
            "url": null,
            "version": 3,
            "can_edit": true,
            "company_platform": false,
        })
    );
    db.sql(&configure(&installation, &next_release, false))
        .await?;
    let err = workspace(&admin, &run).await.expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(capability().await?["customer_ready"], false);

    let expected_contracts: BTreeSet<String> = response_schemas.keys().cloned().collect();
    let tested = tested_contracts
        .lock()
        .expect("tested_contracts lock")
        .clone();
    assert_eq!(tested, expected_contracts);

    // A second lecturer can teach the same sessions. Removing one allocation
    // leaves the other instructor's classroom authority and enrolments intact.
    db.sql(&configure(&installation, &next_release, true))
        .await?;
    let co_instructor = qa::util::random_uuid();
    db.sql(&format!(
        "
    insert into auth.users(id,email,email_confirmed_at)
      values({}, 'co-instructor@example.invalid', now());
    insert into public.user_roles(user_id,role) values({}, 'lecturer');
  ",
        q(&co_instructor),
        q(&co_instructor),
    ))
    .await?;
    let co_assignment = assign(&admin, &run, &co_instructor, qa::util::random_uuid()).await?;
    assert_eq!(co_assignment["status"], "confirmed");
    assert_eq!(workspace(&teacher, &run).await?["access"]["teacher"], true);
    assert_eq!(
        workspace(&co_instructor, &run).await?["access"]["teacher"],
        true
    );
    meeting(&co_instructor, Some(initial_link), 3, &run).await?;
    let co_claim_id = co_assignment["claim_id"]
        .as_str()
        .expect("co_assignment claim_id");
    let co_release: Value = serde_json::from_str(
        &call(
            &admin,
            "academy_release_course_instructor",
            vec![
                run.clone(),
                co_claim_id.to_owned(),
                "Fictional teaching team change".to_owned(),
                qa::util::random_uuid(),
            ],
            "POST",
        )
        .await?,
    )?;
    assert_eq!(
        co_release,
        json!({ "status": "cancelled", "claim_id": co_claim_id })
    );
    let err = workspace(&co_instructor, &run)
        .await
        .expect_err("expected 42501");
    assert!(err.matches("42501"), "{err}");
    assert_eq!(workspace(&teacher, &run).await?["access"]["teacher"], true);
    assert_eq!(
        workspace(&participant, &run).await?["access"]["learner"],
        true
    );

    println!(
        "PASS {edition} scheduling without commerce, retained assignments, enrolments, welcome, meeting, chat, grace, expiry and restricted routes"
    );
    Ok(())
}

#[tokio::test]
async fn db_academy_instructor_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_instructor_self_hosted") {
        return;
    }

    with_default_test_database("academy_instructor", |db| async move {
        check_course_access(db, "customer-self-hosted").await
    })
    .await
    .expect("db_academy_instructor_self_hosted failed");
}

#[tokio::test]
async fn db_academy_instructor_managed() {
    if !qa::require_portal_test_mode("db_academy_instructor_managed") {
        return;
    }

    with_default_test_database("academy_instructor", |db| async move {
        check_course_access(db, "customer-managed").await
    })
    .await
    .expect("db_academy_instructor_managed failed");
}

#[tokio::test]
async fn db_academy_instructor_upgrade() {
    if !qa::require_portal_test_mode("db_academy_instructor_upgrade") {
        return;
    }

    with_test_database(
        "academy_instructor_upgrade",
        TestDatabaseOptions::migrations_through("20261122016040"),
        |db| async move {
            let installation = qa::util::random_uuid();
            let organisation = qa::util::random_uuid();
            let template = qa::util::random_uuid();
            let course = qa::util::random_uuid();
            let admin = qa::util::random_uuid();
            let teacher = qa::util::random_uuid();
            let now = now_ms();
            let date = |days: i64| format_utc_millis(now + days * 86_400_000);
            let terms = AcademyTerms {
                installation_id: installation.clone(),
                edition: "customer-self-hosted".to_owned(),
                release_commit: "cd".repeat(20),
                issued_at: date(-2)?,
                starts_at: date(-1)?,
                expires_at: date(10)?,
                grace_until: date(11)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 20,
                    storage_bytes: 2_000_000,
                    api_requests_per_minute: 60,
                },
            };
            let keys = AcademyKeyPair::generate()?;
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: sign_academy_licence(&terms, &keys.signing_key)?,
                    public_key: keys.verifying_key,
                    expected: AcademyExpected::from(&terms),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            db.sql(&format!(
                "select private.configure_academy_course_access({},{},true);
      insert into auth.users(id,email,email_confirmed_at) values
        ({},'upgrade-admin@example.invalid',now()),({},'upgrade-teacher@example.invalid',now());
      insert into public.user_roles(user_id,role) values({},'admin'),({},'lecturer');
      insert into public.organisations(id,name) values({},'Fictional academy');
      insert into public.course_templates(id,title) values({},'Fictional retained course');
      insert into public.course_runs(id,template_id,organisation_id) values({},{},{});
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values({},now()+interval '2 days',now()+interval '49 hours');",
                q(&installation),
                q(&terms.release_commit),
                q(&admin),
                q(&teacher),
                q(&admin),
                q(&teacher),
                q(&organisation),
                q(&template),
                q(&course),
                q(&template),
                q(&organisation),
                q(&course),
            ))
            .await?;

            let assignment_key = qa::util::random_uuid();
            let release_key = qa::util::random_uuid();
            let assign = || {
                let db = db.clone();
                let admin = admin.clone();
                let course = course.clone();
                let teacher = teacher.clone();
                let assignment_key = assignment_key.clone();
                async move {
                    db.actor_json(
                        &admin,
                        &format!(
                            "select public.academy_assign_course_instructor({},{},{})",
                            q(&course),
                            q(&teacher),
                            q(&assignment_key),
                        ),
                    )
                    .await
                }
            };
            let previous = assign().await?;
            assert_eq!(previous["status"], "confirmed");
            let prev_claim_id = previous["claim_id"]
                .as_str()
                .expect("previous claim_id")
                .to_owned();
            let release = || {
                let db = db.clone();
                let admin = admin.clone();
                let course = course.clone();
                let prev_claim_id = prev_claim_id.clone();
                let release_key = release_key.clone();
                async move {
                    db.actor_json(
                        &admin,
                        &format!(
                            "select public.academy_release_course_instructor({},{},'Fictional legacy release',{})",
                            q(&course),
                            q(&prev_claim_id),
                            q(&release_key),
                        ),
                    )
                    .await
                }
            };
            let released = release().await?;
            assert_eq!(
                released,
                json!({
                    "status": "cancelled",
                    "claim_id": prev_claim_id,
                })
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.job_lifecycle_requests where request_id={}",
                    q(&release_key),
                ))
                .await?,
                "1"
            );
            let retained = || {
                let db = db.clone();
                let prev_claim_id = prev_claim_id.clone();
                async move {
                    db.sql_json(&format!(
                        "select jsonb_build_object('assignment',to_jsonb(allocation),'claim',to_jsonb(claim),
        'sessions',(select jsonb_agg(to_jsonb(session) order by session.id)
          from public.assignment_sessions session where session.claim_id=claim.id))
        from private.academy_course_instructors allocation join public.job_claims claim on claim.id=allocation.claim_id
        where claim.id={}",
                        q(&prev_claim_id),
                    ))
                    .await
                }
            };
            let before = retained().await?;
            db.sql(qa::util::read_migration_text(
                "20261122016050_academy_instructor_scheduling_without_commerce.sql",
            )?)
            .await?;
            assert_eq!(release().await?, released);
            assert_eq!(assign().await?, released);
            assert_eq!(retained().await?, before);

            println!(
                "PASS existing Academy release request replays after upgrade with original assignment and sessions preserved"
            );
            Ok(())
        },
    )
    .await
    .expect("db_academy_instructor_upgrade failed");
}
