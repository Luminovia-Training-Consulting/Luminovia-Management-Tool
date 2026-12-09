/** Exercise course-tool plans through the real dispatcher and native staff transitions. */
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { quoteSql as q, withTestDatabase } from "./testing/database.mjs";
import { takeoverLecturerFixtures } from "./testing/takeover-fixtures.mjs";

await withTestDatabase("platform_json_course_tools", async ({ actor, sql }) => {
  const [admin, teacher, learner, company, outline, version] = Array.from(
    { length: 6 },
    () => randomUUID(),
  );
  const teacherName = "Fictional instructor for course tools";
  await sql(`
    insert into auth.users(id) values (${q(admin)}),(${q(teacher)}),(${q(learner)});
    insert into public.user_roles(user_id,role) values
      (${q(admin)},'admin'),(${q(teacher)},'management'),(${q(teacher)},'lecturer'),(${q(learner)},'participant');
    update public.profiles set display_name=${q(teacherName)} where id=${q(teacher)};
    insert into public.organisations(id,name) values (${q(company)},'Fictional course tools company');
  `);
  await takeoverLecturerFixtures(sql, [teacher]);
  await actor(
    admin,
    `select public.set_company_premium(${q(company)},true,0,${q(randomUUID())})`,
  );
  const start = "2064-05-01T10:00:00+02:00";
  const end = "2064-05-01T12:30:00+02:00";
  const coursePackage = {
    format: "luminovia.course",
    version: 1,
    course: { title: "Fictional course tools source" },
    run: {
      time_zone: "Europe/Berlin",
      delivery_type: "online",
      sessions: [{ starts_at: start, ends_at: end }],
    },
    offer: {
      linked_course: true,
      audience: "marketplace",
      terms: "Fictional assignment terms",
      requires_contract: false,
      pricing: {
        basis: "gross",
        amount: 350,
        total_amount: 350,
        currency: "EUR",
        rate_unit: "fixed_total",
        platform_percent: 50,
      },
      assignee: { display_name: teacherName },
    },
  };
  const assigned = JSON.parse(
    await actor(
      admin,
      `select public.import_course_json(${q(randomUUID())},${q(company)},${q(JSON.stringify(coursePackage))}::jsonb,true)`,
    ),
  );
  const run = assigned.course_run_id;
  await sql(`
    insert into private.course_readiness_settings(course_run_id,meeting_url,instructions)
      values (${q(run)},'https://meet.example.invalid/private-topic','Existing confidential course instructions');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values (${q(outline)},${q(teacher)},${q(teacher)},'personal','material','Fictional plan.pdf','application/pdf',10,'clean',${q(randomUUID())});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values (${q(version)},${q(outline)},${q(teacher)},${q(randomUUID())},1,'fixture/${version}','Fictional plan.pdf','application/pdf',10,'clean',${q("a".repeat(64))});
    update public.documents set current_version_id=${q(version)} where id=${q(outline)};
  `);
  const read = (kind) => ({ key: kind, action: "read", kind, id: run });
  const update = (kind, revision, values) => ({
    ...read(kind),
    action: "update",
    revision,
    values,
  });
  const plan = async (
    operations,
    { who = admin, apply = true, request = randomUUID() } = {},
  ) =>
    JSON.parse(
      await actor(
        who,
        `
      set local request.path='/rpc/platform_json_plan';
      set local request.method='POST';
      select public.require_portal_access();
      select public.platform_json_plan(${q(JSON.stringify({ format: "luminovia.platform.plan", version: 1, operations }))},${q(request)},${apply})
    `,
      ),
    );
  const readiness = "course_readiness";
  const teachingOutline = "course_teaching_outline";
  const exam = "course_exam_configuration";
  const quiz = "course_quiz_draft";

  await assert.rejects(
    () => plan([read(readiness)], { who: learner }),
    /42501/,
  );
  const initial = await plan([
    read(readiness),
    read(teachingOutline),
    read(exam),
    read(quiz),
  ]);
  const [readyBefore, outlineBefore, examBefore, quizBefore] = initial.results;
  assert.equal(readyBefore.values.meeting_url, undefined);
  assert.equal(readyBefore.values.instructions, undefined);
  assert.deepEqual(outlineBefore.editable, []);
  assert.equal(examBefore.values.results, undefined);
  assert.equal(quizBefore.values.questions.length, 0);
  await assert.rejects(
    () =>
      plan([
        update(teachingOutline, outlineBefore.revision, {
          version_id: version,
        }),
      ]),
    /42501/,
  );

  const messages = await sql("select count(*) from public.notifications");
  const edit = [
    update(readiness, readyBefore.revision, {
      materials_required: false,
      preparation_deadline: "2064-04-29T08:00:00Z",
    }),
    update(exam, examBefore.revision, {
      schedule: {
        title: "Fictional course exam",
        visible_from: start,
        starts_at: start,
        ends_at: end,
        pass_percent: 60,
      },
    }),
    update(quiz, quizBefore.revision, {
      questions: [
        { prompt: "Which number is even?", options: ["3", "4"], correct: 1 },
      ],
      pass_percent: 65,
      max_attempts: 2,
    }),
  ];
  const request = randomUUID();
  const preview = await plan(edit, { apply: false, request });
  assert.equal(preview.results[0].values.materials_required, false);
  assert.equal(preview.results[1].values.required, true);
  assert.equal(preview.results[2].values.published, false);
  assert.deepEqual(
    await plan([
      read(readiness),
      read(teachingOutline),
      read(exam),
      read(quiz),
    ]),
    initial,
  );
  assert.equal(
    await sql("select count(*) from public.notifications"),
    messages,
  );
  const saved = await plan(edit, { request });
  assert.deepEqual(await plan(edit, { request }), saved);
  assert.equal(
    await sql(
      `select meeting_url from private.course_readiness_settings where course_run_id=${q(run)}`,
    ),
    "https://meet.example.invalid/private-topic",
  );
  assert.equal(
    await sql(
      `select instructions from private.course_readiness_settings where course_run_id=${q(run)}`,
    ),
    "Existing confidential course instructions",
  );
  assert.equal(
    await sql("select count(*) from private.course_quiz_attempts"),
    "0",
  );
  assert.equal(
    await sql("select count(*) from private.course_exam_results"),
    "0",
  );
  await assert.rejects(
    () => plan([update(exam, examBefore.revision, { required: false })]),
    /PT409/,
  );
  await assert.rejects(
    () => plan([update(quiz, saved.results[2].revision, { published: true })]),
    /22023/,
  );

  const teacherOutline = (await plan([read(teachingOutline)], { who: teacher }))
    .results[0];
  assert.equal(teacherOutline.values.can_update, true);
  assert.deepEqual(teacherOutline.editable, ["version_id"]);
  const linkedOutline = await plan(
    [update(teachingOutline, teacherOutline.revision, { version_id: version })],
    { who: teacher },
  );
  assert.equal(linkedOutline.results[0].revision, "1");
  const outlineRead = (await plan([read(teachingOutline)])).results[0];
  assert.equal(outlineRead.values.outlines[0].document.version_id, version);
  assert.equal(outlineRead.values.outlines[0].document.object_path, undefined);
  await assert.rejects(
    () =>
      plan(
        [
          update(teachingOutline, teacherOutline.revision, {
            version_id: version,
          }),
        ],
        { who: teacher },
      ),
    /PT409/,
  );

  await actor(
    admin,
    `select public.course_workspace_action(${q(run)},'quiz_config',
    ${q(JSON.stringify({ ...edit[2].values, published: true }))}::jsonb,${saved.results[2].revision})`,
  );
  const published = (await plan([read(quiz)])).results[0];
  assert.deepEqual(published.editable, []);
  await assert.rejects(
    () => plan([update(quiz, published.revision, { max_attempts: 1 })]),
    /PT409/,
  );
  assert.equal((await plan([read(quiz)])).results[0].values.published, true);

  const curriculum = "course_curriculum_draft";
  const initialCurriculum = (await plan([read(curriculum)])).results[0];
  assert.equal(initialCurriculum.revision, "0:0");
  const authored = {
    content: {
      modules: [
        {
          id: randomUUID(),
          title: "First module",
          description: "Course introduction",
          lessons: [
            {
              id: randomUUID(),
              title: "First lesson",
              objectives: "Follow the fictional exercise",
              duration_minutes: 30,
              body: {
                type: "doc",
                content: [
                  {
                    type: "paragraph",
                    content: [{ type: "text", text: "Complete the exercise." }],
                  },
                ],
              },
              blocks: [
                {
                  id: randomUUID(),
                  kind: "practice",
                  title: "Exercise",
                  text: "Try the example.",
                  answer: "Review the example.",
                },
              ],
            },
          ],
        },
      ],
    },
  };
  const saveDraft = update(curriculum, initialCurriculum.revision, authored);
  const previewDraft = await plan([saveDraft], { apply: false });
  assert.equal(previewDraft.results[0].revision, "0:1");
  assert.deepEqual(
    (await plan([read(curriculum)])).results[0],
    initialCurriculum,
  );
  const savedDraft = await plan([saveDraft]);
  assert.equal(savedDraft.results[0].revision, "0:1");
  assert.equal(
    await sql(
      `select count(*) from private.course_content_revisions where course_run_id=${q(run)}`,
    ),
    "0",
  );
  await actor(
    admin,
    `select public.course_content_action(${q(run)},'request_review','{"published_version":0,"draft_version":1}'::jsonb)`,
  );
  const pendingDraft = (await plan([read(curriculum)])).results[0];
  assert.deepEqual(pendingDraft.editable, []);
  assert.equal(pendingDraft.values.review_state, "requested");
  await assert.rejects(
    () => plan([update(curriculum, pendingDraft.revision, authored)]),
    /PT409/,
  );
});
