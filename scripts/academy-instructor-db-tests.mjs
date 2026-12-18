/** Exercises dedicated academy licence, course access and assignments on disposable databases. */
import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { readMigrationText } from "./testing/migration-files.mjs";
import { z } from "zod";
import { academyOpenApi } from "../src/features/developer-api/academy-contract.ts";
import { portalHttpAliasPrefix } from "../src/features/developer-api/portal-http-contract.ts";
import { signAcademyLicence } from "./testing/academy-installation.mjs";
import { prepareAcademyInstallation } from "./testing/academy-installation.mjs";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";

const gate = (name, method = "POST", headers = {}) =>
  `set local request.path=${q(`/rpc/${name}`)}; set local request.method=${q(method)};
    set local request.headers=${q(JSON.stringify(headers))}; select public.require_portal_access();`;
const configure = (id, release, enabled = true) =>
  `select private.configure_academy_course_access(${q(id)},${q(release)},${enabled})`;

// These operations need state owned by the listed SQL fixtures, such as a
// published quiz, a confirmed scan or a registered external tool.
const featureFixtureOperations = new Map([
  ["academy-branding-db-tests.mjs", ["export_admin_audit_events"]],
  [
    "academy-course-creation-db-tests.mjs",
    ["course_timeline", "course_creator_drafts", "course_creator_draft_action"],
  ],
  [
    "course-bulk-archive-db-tests.mjs",
    ["academy_course_archive_runs", "archive_course_runs"],
  ],
  [
    "course-series-db-tests.mjs",
    ["course_series_for_run", "revise_course_series"],
  ],
  [
    "course-scorm-runtime-db-tests.mjs",
    ["read_course_scorm_runtime", "save_course_scorm_runtime"],
  ],
  [
    "learning-program-db-tests.mjs",
    [
      "set_learning_program_prerequisite",
      "learning_program_grade_report",
      "set_learning_program_path_exception",
      "learning_program_cohort_grades",
      "configure_learning_program_curriculum",
    ],
  ],
  [
    "academy-course-document-db-tests.mjs",
    [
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
  ],
  [
    "course-workspace-db-tests.mjs",
    [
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
  ],
  ["course-submissions-db-tests.mjs", ["set_course_exam_extra_time"]],
  ["academy-course-quiz-pool-db-tests.mjs", ["start_course_quiz_pool"]],
  [
    "academy-course-h5p-import-db-tests.mjs",
    ["course_h5p_question_import", "course_h5p_collection_import"],
  ],
  [
    "academy-question-bank-db-tests.mjs",
    [
      "course_question_bank",
      "course_question_bank_action",
      "save_course_quiz_draft",
    ],
  ],
  [
    "academy-course-competency-db-tests.mjs",
    ["course_competencies", "course_competency_action"],
  ],
  [
    "academy-course-peer-feedback-db-tests.mjs",
    [
      "course_peer_feedback",
      "course_peer_feedback_attachment",
      "course_peer_feedback_action",
      "course_scorm_packages",
      "course_scorm_action",
    ],
  ],
  [
    "course-assignments-db-tests.mjs",
    ["course_assignments", "course_assignment_action"],
  ],
  [
    "course-completion-policy-db-tests.mjs",
    ["course_completion_policy", "course_completion_policy_action"],
  ],
  [
    "academy-course-text-exam-db-tests.mjs",
    [
      "course_text_exam",
      "course_text_exam_action",
      "course_text_exam_grade_export",
    ],
  ],
  [
    "course-h5p-playback-db-tests.mjs",
    ["course_h5p_packages", "course_h5p_action"],
  ],
  ["course-curriculum-catalogue-db-tests.mjs", ["course_curriculum_catalogue"]],
]);
const featureFixturePaths = new Set(
  [...featureFixtureOperations.values()]
    .flat()
    .map((endpoint) => `/rest/v1/rpc/${endpoint}`),
);
await Promise.all(
  [...featureFixtureOperations].map(async ([fixture, endpoints]) => {
    const source = await readFile(new URL(fixture, import.meta.url), "utf8");
    for (const endpoint of endpoints) {
      assert.match(
        source,
        new RegExp(`\\b${endpoint}\\b`),
        `${fixture} must exercise ${endpoint}`,
      );
    }
  }),
);

const checkCourseAccess = async ({ sql, actor }, edition) => {
  const [
    installation,
    org,
    template,
    run,
    conflictingRun,
    admin,
    teacher,
    participant,
    guest,
    foreign,
    membership,
    companyContact,
  ] = Array.from({ length: 12 }, randomUUID);
  const { paths } = academyOpenApi("https://academy.example.invalid", {
    name: "Practice Academy",
    installationId: installation,
    edition,
  });
  for (const endpoint of featureFixturePaths)
    assert.ok(paths[endpoint], endpoint);
  const responseSchemas = new Map(
    // These response fixtures invoke canonical SQL endpoints without HTTP.
    // Separate fixtures cover authoring, material, submissions, attendance,
    // exams, course series, learning programmes, administration and mail delivery recovery.
    Object.entries(paths)
      .filter(([path]) => !path.startsWith(portalHttpAliasPrefix))
      .filter(([path]) => !featureFixturePaths.has(path))
      .filter(
        ([path]) =>
          ![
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
          ].includes(path),
      )
      .map(([path, operations]) => {
        const operation = operations.get ?? operations.post;
        const schema =
          operation?.responses["200"]?.content?.["application/json"]?.schema;
        assert.ok(
          schema,
          `Expected a documented SQL JSON response for ${path}`,
        );
        return [path.split("/").at(-1), z.fromJSONSchema(schema)];
      }),
  );
  const testedContracts = new Set();
  const checkResponse = (endpoint, payload) => {
    const result = responseSchemas.get(endpoint).safeParse(payload);
    assert.ok(result.success, `${endpoint} response: ${result.error?.message}`);
    testedContracts.add(endpoint);
    return payload;
  };
  const key = generateKeyPairSync("ed25519");
  const now = Date.now();
  const date = (days) => new Date(now + days * 86_400_000).toISOString();
  const terms = {
    installation_id: installation,
    edition,
    release_commit: "ab".repeat(20),
    issued_at: date(-8),
    starts_at: date(-1),
    expires_at: date(20),
    grace_until: date(25),
    limits: {
      seat_count: 20,
      storage_bytes: 20000000,
      api_requests_per_minute: 60,
    },
    modules: ["lms"],
  };
  const signed = signAcademyLicence(terms, key.privateKey);
  const prepared = await prepareAcademyInstallation(
    {
      envelope: signed,
      publicKey: key.publicKey,
      expected: terms,
      now,
    },
    sql,
  );
  assert.equal(prepared.licence_status, "active");
  const capability = async () =>
    checkResponse(
      "installation_capabilities",
      JSON.parse(
        await sql(`begin;set local role anon;${gate("installation_capabilities", "GET")}
      select public.installation_capabilities();commit;`),
      ),
    );
  assert.deepEqual(await capability(), prepared);
  assert.equal(prepared.customer_ready, false);
  assert.deepEqual(
    await prepareAcademyInstallation(
      {
        envelope: signed,
        publicKey: key.publicKey,
        expected: terms,
        now,
      },
      sql,
    ),
    prepared,
  );

  // The provider still uses the ordinary migrated actor and scheduling tables.
  await sql(`insert into auth.users(id,email,email_confirmed_at) values
      (${q(admin)},'academy-admin@example.invalid',now()),
      (${q(teacher)},'academy-teacher@example.invalid',now()),
      (${q(participant)},'academy-learner@example.invalid',now()),
      (${q(guest)},'academy-guest@example.invalid',now()),
      (${q(foreign)},'academy-other-learner@example.invalid',now()),
      (${q(companyContact)},'academy-company-contact@example.invalid',now());
    update public.profiles set display_name='Fictional instructor' where id=${q(teacher)};
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(teacher)},'lecturer'),(${q(participant)},'participant'),
      (${q(guest)},'guest'),(${q(foreign)},'participant'),(${q(companyContact)},'client');
    insert into public.organisations(id,name) values(${q(org)},'Fictional academy');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values(${q(companyContact)},${q(org)});
    insert into public.course_templates(id,title) values(${q(template)},'Practical training');
    insert into public.course_runs(id,template_id,organisation_id)
      values(${q(run)},${q(template)},${q(org)}),(${q(conflictingRun)},${q(template)},${q(org)});
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values(${q(run)},now()+interval '1 day',now()+interval '25 hours'),
        (${q(run)},now()+interval '2 days',now()+interval '49 hours'),
        (${q(conflictingRun)},now()+interval '1 day',now()+interval '26 hours');
    insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
    ) select ${q(membership)},${q(org)},${q(admin)},${q(randomUUID())},luminovia_user_id,id,'accepted',now()+interval '2 days'
      from public.profiles where id=${q(participant)};
    insert into private.company_participant_memberships(
      organisation_id,user_id,status,link_request_id,invited_by,joined_at
    ) values(${q(org)},${q(participant)},'active',${q(membership)},${q(admin)},now());`);
  const call = async (who, endpoint, args = [], method = "POST") => {
    const value = await actor(
      who,
      `${gate(endpoint, method)} select public.${endpoint}(${args.map(q).join(",")})`,
    );
    if (responseSchemas.has(endpoint)) {
      const scalar = [
        "academy_ensure_course_chat",
        "send_course_chat_message",
        "send_course_chat_attachment",
      ].includes(endpoint);
      const boolean = [
        "portal_access",
        "authenticator_settings_available",
        "import_table_row",
      ].includes(endpoint);
      if (boolean) assert.match(value, /^[tf]$/);
      if (boolean) {
        checkResponse(endpoint, value === "t");
      } else {
        checkResponse(endpoint, scalar ? value : JSON.parse(value));
      }
    }
    return value;
  };
  const workspace = (who, course) =>
    call(who, "course_workspace", [course], "GET").then(JSON.parse);
  const workspaces = (who) =>
    call(who, "my_course_workspaces").then(JSON.parse);
  const enrol = (who, target, status = "enrolled") =>
    call(who, "manage_course_enrolment", [run, target, status]);
  const initialLink = "https://example.invalid/academy-room?code=fictional";
  const updatedLink = "https://example.invalid/renewed-room";
  const meetingWrite = (url, version, course = run) =>
    `select public.set_course_meeting_link(${q(course)},${url === null ? "null" : q(url)},${version})`;
  const meeting = (who, url, version, course) =>
    actor(
      who,
      `${gate("set_course_meeting_link")} ${meetingWrite(url, version, course)}`,
    ).then((value) =>
      checkResponse("set_course_meeting_link", JSON.parse(value)),
    );
  // Simulate direct RPC execution, independently of the HTTP pre-request hook.
  const directMeeting = (who, url, version) =>
    actor(who, meetingWrite(url, version));
  const initialWelcome = [
    "Bring your notebook",
    "Practise the basics",
    "Open the course workspace",
  ];
  const welcome = (who, course = run) =>
    call(who, "course_welcome_content", [course], "GET").then(JSON.parse);
  const publishWelcome = (
    who,
    version,
    content = initialWelcome,
    course = run,
  ) =>
    call(who, "publish_course_welcome_content", [
      course,
      ...content,
      version,
    ]).then(JSON.parse);
  const directWelcome = (who, version) =>
    actor(
      who,
      `select public.publish_course_welcome_content(${[run, ...initialWelcome, version].map(q).join(",")})`,
    );
  const rooms = (who, course = run) =>
    call(who, "course_chat_rooms", [course], "GET").then(JSON.parse);
  const openChat = (who, course = run) =>
    call(who, "academy_ensure_course_chat", [course]);
  const readChat = (who, room) =>
    call(who, "course_chat_messages", [room], "GET").then(JSON.parse);
  const postChat = (who, room, text, key = randomUUID()) =>
    call(who, "send_course_chat_message", [room, text, key]);
  const marker = (who, room) =>
    actor(
      who,
      `select revision from public.course_chat_activity where room_id=${q(room)}`,
    );
  const candidateConfiguration = configure(installation, terms.release_commit);
  await assert.rejects(actor(admin, candidateConfiguration), /42501/);
  await assert.rejects(
    sql(`set role service_role;${candidateConfiguration}`),
    /42501/,
  );
  await assert.rejects(
    sql(configure(randomUUID(), terms.release_commit)),
    /55000/,
  );
  await assert.rejects(sql(configure(installation, "ee".repeat(20))), /55000/);
  await assert.rejects(workspace(admin, run), /42501/);
  await assert.rejects(enrol(admin, participant), /42501/);
  await assert.rejects(meeting(admin, initialLink, 0), /42501/);
  await assert.rejects(directMeeting(admin, initialLink, 0), /42501/);
  await assert.rejects(welcome(admin), /42501/);
  await assert.rejects(rooms(admin), /42501/);
  await assert.rejects(openChat(admin), /42501/);
  await assert.rejects(publishWelcome(admin, 0), /42501/);
  await assert.rejects(directWelcome(admin, 0), /42501/);
  await assert.rejects(
    actor(
      admin,
      `select public.manage_course_enrolment(${q(run)},${q(participant)},'enrolled')`,
    ),
    /42501/,
  );
  const requestId = randomUUID();
  const assign = async (who, course, target, id = requestId) =>
    call(who, "academy_assign_course_instructor", [course, target, id]).then(
      JSON.parse,
    );
  await assert.rejects(assign(admin, run, teacher), /42501/);
  await sql(candidateConfiguration);
  await sql(candidateConfiguration);
  assert.deepEqual(
    JSON.parse(await sql("select public.installation_capabilities()")),
    prepared,
  );
  const assertDocumentedGate = async (grace = false) => {
    for (const [path, operations] of Object.entries(paths)) {
      if (!path.startsWith("/rest/v1/rpc/")) continue;
      const method = operations.get ? "GET" : "POST";
      const endpoint = path.split("/").at(-1);
      const request = actor(admin, gate(endpoint, method));
      if (grace && operations.post?.["x-portal-licence"] === "active") {
        await assert.rejects(request, /42501/);
      } else {
        await request;
      }
    }
  };
  await assertDocumentedGate();
  const curriculum = JSON.parse(await call(admin, "course_content_studio", [run], "GET"));
  assert.equal(curriculum.published_version, 0);
  const curriculumDraft = JSON.parse(await call(admin, "course_content_action", [
    run, "save_draft", JSON.stringify({
      published_version: 0,
      draft_version: 0,
      content: { modules: [] },
    }),
  ]));
  assert.equal(curriculumDraft.draft_version, 1);
  await assert.rejects(workspaces(guest), /42501/);
  for (const role of ["anon", "service_role"]) {
    await assert.rejects(
      sql(
        `begin;set local role ${role};${gate("my_course_workspaces")};commit;`,
      ),
      /42501/,
    );
  }
  for (const endpoint of [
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
  ]) {
    await assert.rejects(actor(admin, gate(endpoint)), /42501/);
  }
  for (const [path, method] of [
    ["/jobs", "GET"],
    ["/profiles", "GET"],
    ["/", "GET"],
    ["/rpc/course_workspace/", "GET"],
    ["/rpc/course_workspace", "PATCH"],
    ["/rpc/academy_assign_course_instructor", "GET"],
    ["/rpc/set_course_meeting_link", "GET"],
    ["/rpc/set_course_meeting_link", "HEAD"],
    ["/rpc/course_document_access", "GET"],
    ["/rpc/course_document_access", "HEAD"],
    ["/rpc/publish_course_welcome_content", "GET"],
    ["/rpc/publish_course_welcome_content", "HEAD"],
    ["/rpc/academy_ensure_course_chat", "GET"],
    ["/rpc/send_course_chat_message", "GET"],
    ["/rpc/send_course_chat_attachment", "GET"],
    ["/rpc/course_chat_attachment_access", "GET"],
    ["/course_chat_activity", "GET"],
    ["/messages", "GET"],
  ]) {
    await assert.rejects(
      actor(
        admin,
        `set local request.path=${q(path)};set local request.method=${q(method)};select public.require_portal_access()`,
      ),
      /42501/,
    );
  }
  for (const header of ["accept-profile", "content-profile"]) {
    await assert.rejects(
      actor(
        admin,
        gate("course_workspace", "POST", { [header]: "graphql_public" }),
      ),
      /42501/,
    );
  }
  await assert.rejects(assign(teacher, run, teacher), /42501/);
  assert.equal((await assign(admin, run, participant)).status, "not_eligible");
  const [privateEvent, unavailable] = Array.from({ length: 2 }, randomUUID);
  await sql(`insert into public.personal_events(id,user_id,title,starts_at,ends_at)
    select ${q(privateEvent)},${q(teacher)},'Confidential fixture appointment',starts_at,ends_at
    from public.course_sessions where course_run_id=${q(run)} order by starts_at limit 1`);
  assert.deepEqual(await assign(admin, run, teacher, randomUUID()), {
    status: "conflict",
  });
  await sql(`delete from public.personal_events where id=${q(privateEvent)};
    insert into public.lecturer_availability(id,user_id,kind,starts_at,ends_at)
    select ${q(unavailable)},${q(teacher)},'unavailable',starts_at,ends_at
    from public.course_sessions where course_run_id=${q(run)} order by starts_at limit 1`);
  assert.deepEqual(await assign(admin, run, teacher, randomUUID()), {
    status: "conflict",
  });
  assert.equal(await sql("select count(*) from public.jobs"), "0");
  await sql(`delete from public.lecturer_availability where id=${q(unavailable)};
    insert into public.personal_events(id,user_id,title,starts_at,ends_at)
    select ${q(privateEvent)},${q(teacher)},'Adjacent fictional appointment',ends_at,ends_at+interval '10 minutes'
    from public.course_sessions where course_run_id=${q(run)} order by ends_at desc limit 1;
    create or replace function private.lecturer_job_quote(p_user_id uuid,p_job_id uuid)
    returns jsonb language plpgsql stable security definer set search_path='' as $$
    begin raise exception 'Academy instructor assignment reached commercial pricing'; end;
    $$;
    create or replace function private.current_contract_for_interval(p_user_id uuid,p_starts_at timestamptz,p_ends_at timestamptz)
    returns uuid language plpgsql stable security definer set search_path='' as $$
    begin raise exception 'Academy instructor assignment reached commercial contracts'; end;
    $$;`);

  const candidates = await call(
    admin,
    "academy_course_instructor_candidates",
    [run, "fictional"],
    "GET",
  ).then(JSON.parse);
  assert.deepEqual(candidates, [
    { id: teacher, name: "Fictional instructor", assignment_id: null },
  ]);
  assert.equal(
    await sql(`select private.company_premium_enabled(${q(org)})`),
    "f",
  );
  assert.equal(await call(admin, "portal_access"), "t");
  assert.equal(await call(admin, "authenticator_settings_available"), "f");
  assert.deepEqual(
    JSON.parse(await call(admin, "course_workspace_entitlement", [run])),
    { lms_enabled: true },
  );
  const adminView = await workspace(admin, run);
  assert.equal(adminView.lms_enabled, true);
  assert.deepEqual(
    JSON.parse(
      await call(admin, "search_course_materials", [run, "", "material", 0]),
    ),
    [],
  );
  await call(admin, "learning_analytics_access");
  await call(admin, "learning_analytics_report", [
    "staff",
    date(-7).slice(0, 10),
    date(30).slice(0, 10),
  ]);
  // The documented rating report passes the same gate and response schema as
  // other Academy reads. The fixture has no completed courses to include yet.
  assert.deepEqual(
    await call(admin, "course_instructor_rating_overview", [org]).then(JSON.parse),
    [],
  );
  await assert.rejects(
    call(participant, "course_instructor_rating_overview", [org]),
    /42501/,
  );
  assert.deepEqual(adminView.meeting_link, {
    url: null,
    can_edit: true,
    version: 0,
  });
  assert.deepEqual(await rooms(admin), []);
  await assert.rejects(openChat(teacher), /42501/);
  await assert.rejects(openChat(participant), /42501/);
  const [room, replayedRoom] = await Promise.all([
    openChat(admin),
    openChat(admin),
  ]);
  assert.match(room, /^[0-9a-f-]{36}$/);
  assert.equal(replayedRoom, room);
  assert.deepEqual(await rooms(admin), [
    { id: room, title: "Practical training", can_post: true },
  ]);
  assert.equal(
    await sql(`select count(*) from public.audit_events
    where resource_id=${q(room)} and action='course.chat.opened'`),
    "1",
  );
  await assert.rejects(readChat(teacher, room), /42501/);
  await assert.rejects(
    postChat(participant, room, "Before enrolment"),
    /42501/,
  );
  await assert.rejects(meeting(teacher, initialLink, 0), /42501/);
  await assert.rejects(workspace(teacher, run), /42501/);
  await assert.rejects(publishWelcome(teacher, 0), /42501/);
  await assert.rejects(welcome(participant), /42501/);
  await assert.rejects(workspace(participant, run), /42501/);
  await assert.rejects(enrol(teacher, participant), /42501/);
  await assert.rejects(enrol(admin, foreign), /42501/);
  assert.deepEqual(
    (
      await call(admin, "course_enrolment_candidates", [run], "GET").then(
        JSON.parse,
      )
    ).map(({ user_id }) => user_id),
    [participant],
  );
  const participantId = await sql(
    `select luminovia_user_id from public.profiles where id=${q(participant)}`,
  );
  const importArgs = [
    randomUUID(),
    "enrolment",
    run,
    JSON.stringify({ id: participantId }),
  ];
  assert.equal(await call(admin, "import_table_row", importArgs), "t");
  assert.equal(await call(admin, "import_table_row", importArgs), "t");
  const participantView = await workspace(participant, run);
  assert.equal(participantView.access.learner, true);
  assert.equal(participantView.access.staff, false);
  assert.deepEqual(participantView.roster, []);
  assert.equal(participantView.repeat_request, null);
  assert.equal(participantView.meeting_link.can_edit, false);
  assert.deepEqual(
    (await rooms(participant)).map(({ id }) => id),
    [room],
  );
  assert.deepEqual(await readChat(participant, room), []);
  await assert.rejects(readChat(foreign, room), /42501/);
  const messageKey = randomUUID();
  const message = await postChat(
    participant,
    room,
    "Fictional welcome",
    messageKey,
  );
  assert.equal(
    await postChat(participant, room, "Fictional welcome", messageKey),
    message,
  );
  await assert.rejects(
    postChat(participant, room, "Different text", messageKey),
    /22023/,
  );
  const firstMarker = await marker(participant, room);
  assert.match(firstMarker, /^[0-9a-f-]{36}$/);
  assert.equal(await marker(foreign, room), "");
  assert.equal(
    await actor(
      participant,
      `select count(*) from public.messages where id=${q(message)}`,
    ),
    "0",
  );
  const history = await readChat(admin, room);
  assert.equal(history.length, 1);
  assert.equal(history[0].id, message);
  assert.equal(history[0].body, "Fictional welcome");
  assert.equal(history[0].attachment, null);

  const chatPayload = "Fictional exercise for the course chat";
  const digest = createHash("sha256").update(chatPayload).digest("hex");
  const privateRoom = randomUUID();
  const nonmemberAdmin = randomUUID();
  await sql(`insert into public.chat_rooms(id,kind,dm_key) values(${q(privateRoom)},'dm',${q(randomUUID())});
    insert into public.chat_members(room_id,user_id) values(${q(privateRoom)},${q(participant)});
    insert into auth.users(id,email,email_confirmed_at) values(${q(nonmemberAdmin)},'outside-course-admin@example.invalid',now());
    insert into public.user_roles(user_id,role) values(${q(nonmemberAdmin)},'admin')`);
  const reserve = (who, target = room, request = randomUUID(), hash = digest) =>
    call(who, "reserve_academy_course_chat_file", [
      target,
      "exercise.txt",
      "text/plain",
      chatPayload.length,
      request,
      hash,
    ]).then(JSON.parse);
  const status = (who, draft) =>
    call(who, "course_chat_upload_status", [
      room,
      draft.document_id,
      draft.version_id,
    ]).then((value) => (value ? JSON.parse(value) : null));
  const scan = (draft, action, lease = null, hash = null, scanner = null) =>
    sql(
      "begin;set local role service_role;" +
        gate("academy_course_material_scan") +
        `select public.academy_course_material_scan(${[draft.document_id, draft.version_id, action, lease, hash, scanner].map((entry) => (entry === null ? "null" : q(entry))).join(",")});commit;`,
    );
  const sendAttachment = (who, draft, request = randomUUID()) =>
    call(who, "send_course_chat_attachment", [
      room,
      "",
      request,
      draft.document_id,
      draft.version_id,
    ]);
  const getAttachment = (who, message, version, override = false) =>
    actor(
      who,
      gate("course_chat_attachment_access") +
        `select public.course_chat_attachment_access(${q(message)},${q(version)},${override ? `${q(org)},'Fictional inspection'` : "null,null"})`,
    ).then(JSON.parse);
  await assert.rejects(reserve(participant, privateRoom), /42501/);
  await assert.rejects(reserve(foreign), /42501/);
  await assert.rejects(reserve(nonmemberAdmin), /42501/);
  const uploadRequest = randomUUID();
  const draft = await reserve(participant, room, uploadRequest);
  assert.deepEqual(await reserve(participant, room, uploadRequest), draft);
  await assert.rejects(
    reserve(participant, room, uploadRequest, "c".repeat(64)),
    /PT409/,
  );
  assert.equal(
    (await status(participant, draft)).document.status,
    "quarantined",
  );
  assert.equal(await status(admin, draft), null);
  await assert.rejects(sendAttachment(participant, draft), /42501/);
  await assert.rejects(scan(draft, "begin", null, "c".repeat(64)), /42501/);
  const scanLease = await scan(draft, "begin", null, digest);
  await enrol(admin, participant, "removed");
  assert.equal(await status(participant, draft), null);
  await assert.rejects(
    scan(draft, "clean", scanLease, digest, "Luminovia file format validation v1"),
    /42501/,
  );
  await scan(draft, "end", scanLease);
  await enrol(admin, participant);
  const freshLease = await scan(draft, "begin", null, digest);
  await scan(draft, "clean", freshLease, digest, "Luminovia file format validation v1");
  await scan(draft, "end", freshLease);
  assert.equal(
    (await status(participant, draft)).document.current_version_id,
    draft.version_id,
  );
  assert.deepEqual(
    (await readChat(admin, room)).map((item) => item.attachment),
    [null],
  );
  await assert.rejects(sendAttachment(admin, draft), /42501/);
  await assert.rejects(
    sendAttachment(participant, { ...draft, version_id: randomUUID() }),
    /42501/,
  );
  const attachmentRequest = randomUUID();
  const attachmentMessage = await sendAttachment(
    participant,
    draft,
    attachmentRequest,
  );
  assert.equal(
    await sendAttachment(participant, draft, attachmentRequest),
    attachmentMessage,
  );
  const chatMessage = (await readChat(admin, room)).find(
    ({ id }) => id === attachmentMessage,
  );
  assert.equal(chatMessage.body, "");
  assert.deepEqual(chatMessage.attachment, {
    version_id: draft.version_id,
    name: "exercise.txt",
    size_bytes: chatPayload.length,
  });
  assert.equal(
    (await getAttachment(admin, attachmentMessage, draft.version_id)).sha256,
    digest,
  );
  assert.equal(
    (await getAttachment(participant, attachmentMessage, draft.version_id))
      .version_id,
    draft.version_id,
  );
  await assert.rejects(
    getAttachment(admin, attachmentMessage, draft.version_id, true),
    /42501/,
  );
  await assert.rejects(
    getAttachment(nonmemberAdmin, attachmentMessage, draft.version_id),
    /42501/,
  );
  await assert.rejects(
    getAttachment(nonmemberAdmin, attachmentMessage, draft.version_id, true),
    /42501/,
  );
  await assert.rejects(
    getAttachment(foreign, attachmentMessage, draft.version_id),
    /42501/,
  );
  await assert.rejects(
    getAttachment(participant, attachmentMessage, randomUUID()),
    /42501/,
  );
  await assert.rejects(
    getAttachment(participant, message, draft.version_id),
    /42501/,
  );
  assert.equal(
    await actor(
      participant,
      `select count(*) from public.documents where id=${q(draft.document_id)}`,
    ),
    "0",
  );

  await assert.rejects(meeting(participant, initialLink, 0), /42501/);
  await assert.rejects(meeting(foreign, initialLink, 0), /42501/);
  assert.deepEqual(await welcome(participant), {
    version: 0,
    description: "",
    objectives: "",
    joining_instructions: "",
    heading: "",
    welcome_message: "",
    schedule_information: "",
    contact_instructions: "",
    protect_instructions: false,
    attachment_ids: [],
    published_at: null,
  });
  await assert.rejects(welcome(foreign), /42501/);
  await assert.rejects(publishWelcome(participant, 0), /42501/);
  await assert.rejects(
    publishWelcome(admin, 0, ["x".repeat(4001), "", ""]),
    /22023/,
  );
  await assert.rejects(meeting(admin, "http://example.invalid", 0), /22023/);
  assert.deepEqual(
    (await workspaces(participant)).map(({ id }) => id),
    [run],
  );
  assert.deepEqual(await workspaces(foreign), []);
  await assert.rejects(workspace(participant, conflictingRun), /42501/);
  await assert.rejects(
    call(participant, "course_enrolments", [run], "GET"),
    /42501/,
  );
  assert.deepEqual(
    (await call(admin, "course_enrolments", [run], "GET").then(JSON.parse)).map(
      ({ user_id }) => user_id,
    ),
    [participant],
  );
  await enrol(admin, participant, "removed");
  await assert.rejects(workspace(participant, run), /42501/);
  await assert.rejects(readChat(participant, room), /42501/);
  await assert.rejects(postChat(participant, room, "After removal"), /42501/);
  await assert.rejects(
    getAttachment(participant, attachmentMessage, draft.version_id),
    /42501/,
  );
  assert.equal(await marker(participant, room), "");

  await enrol(admin, participant);
  const result = await assign(admin, run, teacher);
  assert.equal(result.status, "confirmed");
  assert.equal((await workspace(teacher, run)).access.teacher, true);
  assert.equal((await rooms(teacher))[0].can_post, true);
  const teacherMessage = await postChat(
    teacher,
    room,
    "Fictional instructor message",
  );
  assert.notEqual(await marker(participant, room), firstMarker);
  assert.equal((await readChat(participant, room)).at(-1).id, teacherMessage);
  await assert.rejects(readChat(guest, room), /42501/);

  await assert.rejects(
    publishWelcome(teacher, 0, initialWelcome, conflictingRun),
    /42501/,
  );
  const welcomeV1 = await publishWelcome(teacher, 0);
  assert.deepEqual(await welcome(participant), welcomeV1);
  assert.deepEqual(Object.keys(welcomeV1).sort(), [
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
  ]);
  assert.equal(welcomeV1.version, 1);
  assert.equal(welcomeV1.joining_instructions, initialWelcome[2]);
  const concurrentRevisions = await Promise.allSettled([
    publishWelcome(teacher, 1, ["Read chapter one", "", ""]),
    publishWelcome(admin, 1, ["Read chapter two", "", ""]),
  ]);
  assert.equal(
    concurrentRevisions.filter(({ status }) => status === "fulfilled").length,
    1,
  );
  const staleRevision = concurrentRevisions.find(
    ({ status }) => status === "rejected",
  );
  assert.match(String(staleRevision?.reason), /PT409/);
  const currentWelcome = await welcome(participant);
  assert.equal(currentWelcome.version, 2);
  const rosterSummary = JSON.parse(
    await call(teacher, "course_attendance_summary", [run]),
  );
  assert.ok(rosterSummary.rows.some(({ user_id }) => user_id === participant));
  assert.equal(
    (await workspace(companyContact, run)).meeting_link.can_edit,
    true,
  );
  assert.deepEqual(await meeting(companyContact, initialLink, 0), {
    url: initialLink,
    version: 1,
    can_edit: true,
    company_platform: false,
  });
  assert.deepEqual((await workspace(participant, run)).meeting_link, {
    url: initialLink,
    version: 1,
    can_edit: false,
  });
  await assert.rejects(meeting(teacher, updatedLink, 0), /PT409/);
  await assert.rejects(
    meeting(teacher, updatedLink, 0, conflictingRun),
    /42501/,
  );
  assert.deepEqual(await meeting(admin, updatedLink, 1), {
    url: updatedLink,
    version: 2,
    can_edit: true,
    company_platform: false,
  });
  assert.deepEqual(
    (await workspaces(teacher)).map(({ id }) => id),
    [run],
  );
  await assert.rejects(workspace(teacher, conflictingRun), /42501/);
  assert.deepEqual(await assign(admin, run, teacher), result);
  assert.equal(
    (await assign(admin, conflictingRun, teacher)).status,
    "idempotency_conflict",
  );
  assert.equal(
    (await assign(admin, conflictingRun, teacher, randomUUID())).status,
    "conflict",
  );
  assert.equal(
    await sql("select count(*) from public.jobs where status='filled'"),
    "1",
  );
  assert.equal(
    await sql("select count(*) from public.jobs where status='published'"),
    "0",
  );
  assert.equal(
    await sql("select count(*) from public.assignment_sessions"),
    "2",
  );
  assert.equal(
    await sql("select count(*) from private.claim_revenue_ledger"),
    "0",
  );
  assert.equal(
    await sql("select count(*) from private.job_commission_offers"),
    "0",
  );
  assert.equal(
    await sql(
      "select count(*) from public.chat_rooms where kind='lecturer_course'",
    ),
    "0",
  );
  assert.equal(
    await sql(
      `select count(*) from public.job_claims where id=${q(result.claim_id)} and contract_id is null and amount=0 and total_amount=0`,
    ),
    "1",
  );
  const releaseKey = randomUUID();
  const release = (
    who,
    course,
    request = releaseKey,
    reason = "Fictional scheduling change",
  ) =>
    call(who, "academy_release_course_instructor", [
      course,
      result.claim_id,
      reason,
      request,
    ]).then(JSON.parse);
  // Academy allocations use their own audit receipts. Only a course manager
  // sees the sanitized confirmation and release for this exact course.
  const instructorTimeline = (who, course) =>
    actor(
      who,
      `${gate("course_timeline", "GET")}
      select public.course_timeline(${q(course)});`,
    ).then((json) =>
      JSON.parse(json).filter(({ kind }) => kind.startsWith("instructor_")),
    );
  assert.deepEqual(
    (await instructorTimeline(admin, run)).map(({ kind }) => kind),
    ["instructor_confirmed"],
  );
  assert.deepEqual(await instructorTimeline(admin, conflictingRun), []);
  assert.deepEqual(await instructorTimeline(teacher, run), []);
  await assert.rejects(release(teacher, run), /42501/);
  await assert.rejects(release(admin, conflictingRun), /42501/);
  assert.deepEqual(await release(admin, run), {
    status: "cancelled",
    claim_id: result.claim_id,
  });
  const instructorHistory = await instructorTimeline(admin, run);
  assert.deepEqual(
    instructorHistory.map(({ kind }) => kind),
    ["instructor_confirmed", "instructor_released"],
  );
  assert.ok(
    instructorHistory.every(
      (event) => Object.keys(event).sort().join(",") === "at,id,kind",
    ),
  );
  await assert.rejects(
    release(admin, run, releaseKey, "Changed fictional reason"),
    /22023/,
  );
  assert.equal(
    await sql(`select count(*) from private.academy_instructor_release_requests
      where claim_id=${q(result.claim_id)} and request_id=${q(releaseKey)}`),
    "1",
  );
  assert.equal(
    await sql(
      `select count(*) from private.job_lifecycle_requests where result=${q(result.claim_id)}`,
    ),
    "0",
  );
  assert.equal(
    await sql(
      `select count(*) from public.claim_events where claim_id=${q(result.claim_id)}`,
    ),
    "0",
  );
  assert.equal(
    await sql(`select count(*) from public.notifications where
      (resource_id=${q(result.claim_id)} or resource_id=(select job_id from public.job_claims where id=${q(result.claim_id)}))
      and kind in ('claim_confirmed','claim_cancelled','job_matching','job_reopened')`),
    "0",
  );
  assert.deepEqual(
    JSON.parse(
      await sql(`select jsonb_agg(action order by action) from public.audit_events
      where resource_id=${q(result.claim_id)}`),
    ),
    ["academy.instructor.assigned", "academy.instructor.released"],
  );
  assert.equal(
    await sql(`select count(*) from public.chat_members
      where room_id=${q(room)} and user_id=${q(teacher)} and removed_at is not null`),
    "1",
  );
  assert.deepEqual(await release(admin, run), {
    status: "cancelled",
    claim_id: result.claim_id,
  });
  await assert.rejects(workspace(teacher, run), /42501/);
  await assert.rejects(meeting(teacher, initialLink, 2), /42501/);
  assert.deepEqual(await workspaces(teacher), []);
  assert.equal(
    await sql("select count(*) from public.jobs where status='archived'"),
    "1",
  );
  assert.equal(
    await sql("select count(*) from public.jobs where status='published'"),
    "0",
  );
  assert.equal(
    await sql(
      "select count(*) from public.assignment_sessions where released_at is not null",
    ),
    "2",
  );
  assert.deepEqual(await assign(admin, run, teacher), {
    status: "cancelled",
    claim_id: result.claim_id,
  });
  assert.equal(
    (await assign(admin, run, teacher, randomUUID())).status,
    "confirmed",
  );
  const renew = (changes) => {
    const renewal = { ...terms, ...changes };
    return sql(
      `select private.apply_verified_installation_licence(${q(JSON.stringify(renewal))}::jsonb)`,
    );
  };
  // Apply successively issued fixtures, exercising the actual release binding.
  const nextRelease = "11".repeat(20);
  await renew({ release_commit: nextRelease, issued_at: date(-7) });
  await assert.rejects(workspaces(admin), /42501/);
  await assert.rejects(directMeeting(admin, initialLink, 2), /42501/);
  await sql(configure(installation, nextRelease));
  await sql(configure(installation, terms.release_commit, false));
  assert.equal((await workspace(participant, run)).access.learner, true);
  await renew({
    release_commit: nextRelease,
    issued_at: date(-6),
    starts_at: date(-5),
    expires_at: date(-2),
  });
  await assertDocumentedGate(true);
  assert.equal((await workspace(participant, run)).access.learner, true);
  assert.deepEqual((await workspace(teacher, run)).meeting_link, {
    url: updatedLink,
    version: 2,
    can_edit: false,
  });
  await assert.rejects(meeting(admin, null, 2), /42501/);
  assert.deepEqual(await welcome(participant), currentWelcome);
  await assert.rejects(publishWelcome(admin, 2), /42501/);
  assert.equal((await rooms(participant))[0].can_post, false);
  assert.equal((await readChat(participant, room)).length, 3);
  assert.equal(
    (await getAttachment(participant, attachmentMessage, draft.version_id))
      .sha256,
    digest,
  );
  await assert.rejects(reserve(participant), /42501/);
  await assert.rejects(sendAttachment(participant, draft), /42501/);
  await assert.rejects(postChat(participant, room, "Read-only grace"), /42501/);
  await assert.rejects(
    actor(
      participant,
      `select public.send_message(${q(room)},'Raw send',${q(randomUUID())})`,
    ),
    /42501/,
  );
  assert.notEqual(await marker(participant, room), "");

  await assert.rejects(directWelcome(teacher, 2), /42501/);
  await assert.rejects(directMeeting(teacher, null, 2), /42501/);
  await assert.rejects(assign(admin, run, teacher), /42501/);
  await assert.rejects(enrol(admin, participant, "removed"), /42501/);
  await assert.rejects(sql(configure(installation, nextRelease)), /55000/);
  await assert.rejects(
    actor(
      admin,
      `select public.manage_course_enrolment(${q(run)},${q(participant)},'removed')`,
    ),
    /42501/,
  );
  await renew({
    release_commit: nextRelease,
    issued_at: date(-5),
    starts_at: date(-4),
    expires_at: date(-2),
    grace_until: date(-1),
  });
  await assert.rejects(workspaces(participant), /42501/);
  await assert.rejects(workspace(admin, run), /42501/);
  await assert.rejects(directMeeting(admin, null, 2), /42501/);
  await assert.rejects(welcome(participant), /42501/);
  await assert.rejects(rooms(participant), /42501/);
  await assert.rejects(readChat(participant, room), /42501/);
  await assert.rejects(
    getAttachment(participant, attachmentMessage, draft.version_id),
    /42501/,
  );
  assert.equal(await marker(participant, room), "");
  assert.equal(
    await sql(`select count(*) from public.messages where room_id=${q(room)}`),
    "3",
  );

  assert.equal(
    await sql(
      `select count(*) from private.course_welcome_revisions where course_run_id=${q(run)}`,
    ),
    "2",
  );
  assert.equal(
    await sql(
      `select url from private.course_meeting_links where course_run_id=${q(run)}`,
    ),
    updatedLink,
  );
  assert.equal(
    await sql(
      "select count(*) from public.course_enrolments where status='enrolled'",
    ),
    "1",
  );
  assert.equal(
    await sql(
      "select count(*) from private.academy_course_instructors where released_at is null",
    ),
    "1",
  );
  await renew({ release_commit: nextRelease, issued_at: date(-4) });
  assert.deepEqual(await welcome(participant), currentWelcome);
  assert.equal((await workspace(participant, run)).access.learner, true);
  assert.deepEqual(await meeting(admin, null, 2), {
    url: null,
    version: 3,
    can_edit: true,
    company_platform: false,
  });
  await sql(configure(installation, nextRelease, false));
  await assert.rejects(workspace(admin, run), /42501/);
  assert.equal((await capability()).customer_ready, false);
  assert.deepEqual(testedContracts, new Set(responseSchemas.keys()));

  // A second lecturer can teach the same sessions. Removing one allocation
  // leaves the other instructor's classroom authority and enrolments intact.
  await sql(configure(installation, nextRelease));
  const coInstructor = randomUUID();
  await sql(`
    insert into auth.users(id,email,email_confirmed_at)
      values(${q(coInstructor)}, 'co-instructor@example.invalid', now());
    insert into public.user_roles(user_id,role) values(${q(coInstructor)}, 'lecturer');
  `);
  const coAssignment = await assign(admin, run, coInstructor, randomUUID());
  assert.equal(coAssignment.status, "confirmed");
  assert.equal((await workspace(teacher, run)).access.teacher, true);
  assert.equal((await workspace(coInstructor, run)).access.teacher, true);
  await meeting(coInstructor, initialLink, 3);
  assert.deepEqual(
    await call(admin, "academy_release_course_instructor", [
      run,
      coAssignment.claim_id,
      "Fictional teaching team change",
      randomUUID(),
    ]).then(JSON.parse),
    { status: "cancelled", claim_id: coAssignment.claim_id },
  );
  await assert.rejects(workspace(coInstructor, run), /42501/);
  assert.equal((await workspace(teacher, run)).access.teacher, true);
  assert.equal((await workspace(participant, run)).access.learner, true);
  console.log(
    `PASS ${edition} scheduling without commerce, retained assignments, enrolments, welcome, meeting, chat, grace, expiry and restricted routes`,
  );
};

for (const edition of ["customer-self-hosted", "customer-managed"]) {
  await withTestDatabase("academy_instructor", (db) =>
    checkCourseAccess(db, edition),
  );
}

await withTestDatabase(
  "academy_instructor_upgrade",
  async ({ sql, actor }) => {
    const [installation, organisation, template, course, admin, teacher] =
      Array.from({ length: 6 }, randomUUID);
    const date = (days) =>
      new Date(Date.now() + days * 86_400_000).toISOString();
    const terms = {
      installation_id: installation,
      edition: "customer-self-hosted",
      release_commit: "cd".repeat(20),
      issued_at: date(-2),
      starts_at: date(-1),
      expires_at: date(10),
      grace_until: date(11),
      modules: ["lms"],
      limits: {
        seat_count: 20,
        storage_bytes: 2_000_000,
        api_requests_per_minute: 60,
      },
    };
    const keys = generateKeyPairSync("ed25519");
    await prepareAcademyInstallation(
      {
        envelope: signAcademyLicence(terms, keys.privateKey),
        publicKey: keys.publicKey,
        expected: terms,
      },
      sql,
    );
    await sql(`select private.configure_academy_course_access(${q(installation)},${q(terms.release_commit)},true);
      insert into auth.users(id,email,email_confirmed_at) values
        (${q(admin)},'upgrade-admin@example.invalid',now()),(${q(teacher)},'upgrade-teacher@example.invalid',now());
      insert into public.user_roles(user_id,role) values(${q(admin)},'admin'),(${q(teacher)},'lecturer');
      insert into public.organisations(id,name) values(${q(organisation)},'Fictional academy');
      insert into public.course_templates(id,title) values(${q(template)},'Fictional retained course');
      insert into public.course_runs(id,template_id,organisation_id) values(${q(course)},${q(template)},${q(organisation)});
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values(${q(course)},now()+interval '2 days',now()+interval '49 hours');`);
    const assignmentKey = randomUUID();
    const releaseKey = randomUUID();
    const assign = () =>
      actor(
        admin,
        `select public.academy_assign_course_instructor(${q(course)},${q(teacher)},${q(assignmentKey)})`,
      ).then(JSON.parse);
    const previous = await assign();
    assert.equal(previous.status, "confirmed");
    const release = () =>
      actor(
        admin,
        `select public.academy_release_course_instructor(${q(course)},${q(previous.claim_id)},'Fictional legacy release',${q(releaseKey)})`,
      ).then(JSON.parse);
    const released = await release();
    assert.deepEqual(released, {
      status: "cancelled",
      claim_id: previous.claim_id,
    });
    assert.equal(
      await sql(
        `select count(*) from private.job_lifecycle_requests where request_id=${q(releaseKey)}`,
      ),
      "1",
    );
    const retained = () =>
      sql(`select jsonb_build_object('assignment',to_jsonb(allocation),'claim',to_jsonb(claim),
        'sessions',(select jsonb_agg(to_jsonb(session) order by session.id)
          from public.assignment_sessions session where session.claim_id=claim.id))
        from private.academy_course_instructors allocation join public.job_claims claim on claim.id=allocation.claim_id
        where claim.id=${q(previous.claim_id)}`).then(JSON.parse);
    const before = await retained();
    await sql(
      await readMigrationText("20261122016050_academy_instructor_scheduling_without_commerce.sql"),
    );
    assert.deepEqual(await release(), released);
    assert.deepEqual(await assign(), released);
    assert.deepEqual(await retained(), before);
    console.log(
      "PASS existing Academy release request replays after upgrade with original assignment and sessions preserved",
    );
  },
  { migrationsThrough: "20261122016040" },
);
