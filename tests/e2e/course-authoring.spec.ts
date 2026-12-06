import { randomUUID } from "node:crypto";
import { expect, test } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import { actor, api, checked, login } from "./helpers/accounts-support";
import { createAssessmentCourse } from "./helpers/assessment-course";

test.skip(
  process.env.PORTAL_TEST_MODE !== "1",
  "Published course curriculum needs an isolated project with authenticated services.",
);

test("CMS old curriculum links display publications without opening a copied draft", async ({
  page,
}) => {
  const manager = await actor("Fictional lesson librarian", "admin");
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const author = api(process.env.SUPABASE_ANON_KEY!);
  await checked(
    author.auth.signInWithPassword({
      email: manager.email,
      password: process.env.E2E_PASSWORD!,
    }),
  );
  const [organisation, template, source, destination, module, lesson] =
    Array.from({ length: 6 }, randomUUID);
  const suffix = source.slice(0, 8);
  const courseTitle = `Fictional lesson library ${suffix}`;
  const lessonTitle = `Reusable shell lesson ${suffix}`;
  const lessonText = `Fictional published lesson ${suffix}`;
  await checked(
    service
      .from("organisations")
      .insert({ id: organisation, name: courseTitle }),
  );
  await checked(
    service
      .from("course_templates")
      .insert({ id: template, title: courseTitle }),
  );
  await checked(
    service.from("course_runs").insert(
      [source, destination].map((id) => ({
        id,
        template_id: template,
        organisation_id: organisation,
        published: true,
      })),
    ),
  );
  await checked(
    author.rpc("set_company_premium", {
      p_organisation_id: organisation,
      p_enabled: true,
      p_expected_version: 0,
      p_request_id: randomUUID(),
    }),
  );
  const sourceContent = {
    modules: [
      {
        id: module,
        title: "Fictional navigation module",
        description: "",
        lessons: [
          {
            id: lesson,
            title: lessonTitle,
            objectives: "Find the working directory",
            duration_minutes: 12,
            body: {
              type: "doc",
              content: [
                {
                  type: "paragraph",
                  content: [{ type: "text", text: lessonText }],
                },
              ],
            },
          },
        ],
      },
    ],
  };
  const read = (run: string) =>
    checked(author.rpc("course_content_studio", { p_run_id: run }), {
      requireData: true,
    });
  const saved = await checked(
    author.rpc("course_content_action", {
      p_run_id: source,
      p_action: "save_draft",
      p_payload: {
        published_version: 0,
        draft_version: 0,
        content: sourceContent,
      },
    }),
    { requireData: true },
  );
  await checked(
    author.rpc("course_content_action", {
      p_run_id: source,
      p_action: "publish",
      p_payload: { published_version: 0, draft_version: saved.draft_version },
    }),
  );
  const originalPublication = (await read(source)).published_content;

  const catalogue = await checked(
    author.rpc("course_curriculum_catalogue", {
      p_run_id: destination,
      p_search: suffix,
    }),
    { requireData: true },
  );
  expect(catalogue.items).toContainEqual(
    expect.objectContaining({ source_run_id: source, lesson_id: lesson }),
  );
  const { lesson: libraryLesson } = await checked(
    author.rpc("course_curriculum_catalogue", {
      p_run_id: destination,
      p_source_run_id: source,
      p_source_version: 1,
      p_lesson_id: lesson,
    }),
    { requireData: true },
  );
  const copy = { ...libraryLesson, id: randomUUID() };
  const draft = await checked(
    author.rpc("course_content_action", {
      p_run_id: destination,
      p_action: "save_draft",
      p_payload: {
        published_version: 0,
        draft_version: 0,
        content: {
          modules: [
            {
              id: randomUUID(),
              title: "Fictional destination module",
              description: "",
              lessons: [copy],
            },
          ],
        },
      },
    }),
    { requireData: true },
  );
  expect(copy.id).not.toBe(lesson);
  expect(copy.body).toEqual(originalPublication.modules[0].lessons[0].body);

  await login(page, manager.email);
  const curriculum = page.locator("#course-curriculum");
  await page.goto(`/courses/${source}/workspace#course-curriculum`);
  await expect(
    curriculum.getByRole("heading", { name: lessonTitle }),
  ).toBeVisible();
  await expect(curriculum.getByText(lessonText, { exact: true })).toBeVisible();
  const accessibility = await new AxeBuilder({ page })
    .include("#course-curriculum")
    .analyze();
  expect(accessibility.violations).toEqual([]);

  await page.goto(
    `/courses/${destination}/workspace?legacy=learning#course-curriculum`,
  );
  await expect(
    curriculum.getByText(
      "Für diesen Kurs sind noch keine Inhalte veröffentlicht.",
    ),
  ).toBeVisible();
  await expect(curriculum.getByText(lessonTitle, { exact: true })).toHaveCount(
    0,
  );
  await expect(
    curriculum.getByRole("button", { name: "Modul hinzufügen" }),
  ).toHaveCount(0);
  await expect(
    curriculum.getByRole("button", { name: "Lektionsbibliothek" }),
  ).toHaveCount(0);
  expect((await read(destination)).draft_content).toEqual(draft.draft_content);
  expect((await read(source)).published_content).toEqual(originalPublication);
});

test("CMS staff and enrolled learners read the assigned publication without private drafts", async ({
  page,
  browser,
  baseURL,
}, info) => {
  const { manager, learner, run, suffix } =
    await createAssessmentCourse("curriculum");
  const originalTitle = `Fictional lesson ${suffix}`;
  const moduleTitle = `Fictional module ${suffix}`;
  const copyTitle = `Fictional lesson copy ${suffix}`;
  const archivedTitle = `Fictional archived lesson ${suffix}`;
  const draftTitle = `Fictional private draft ${suffix}`;
  const destination = `Fictional destination ${suffix}`;
  const lessonText = `Fictional lesson body ${suffix}`;
  const lesson = {
    id: randomUUID(),
    title: originalTitle,
    objectives: "",
    duration_minutes: 0,
    body: {
      type: "doc",
      content: [
        { type: "paragraph", content: [{ type: "text", text: lessonText }] },
      ],
    },
  };
  const content = {
    modules: [
      {
        id: randomUUID(),
        title: moduleTitle,
        description: "",
        lessons: [lesson],
      },
      {
        id: randomUUID(),
        title: destination,
        description: "",
        lessons: [
          { ...lesson, id: randomUUID(), title: copyTitle },
          { ...lesson, id: randomUUID(), title: archivedTitle, archived: true },
        ],
      },
    ],
  };
  const change = (action: string, payload: object) =>
    checked(
      manager.client.rpc("course_content_action", {
        p_run_id: run,
        p_action: action,
        p_payload: payload,
      }),
      { requireData: true },
    );
  const read = () =>
    checked(learner.client.rpc("course_content_studio", { p_run_id: run }), {
      requireData: true,
    });
  const saved = await change("save_draft", {
    published_version: 0,
    draft_version: 0,
    content,
  });
  const beforePublish = await read();
  expect(beforePublish.published_content.modules).toEqual([]);
  expect(beforePublish.draft_content).toBeNull();
  const revision = { published_version: 0, draft_version: saved.draft_version };
  expect((await change("request_review", revision)).review.state).toBe(
    "requested",
  );
  expect((await change("approve_review", revision)).review.state).toBe(
    "approved",
  );
  const publication = await change("publish", revision);
  expect(publication.published_version).toBe(1);
  const nextDraft = await change("save_draft", {
    published_version: publication.published_version,
    draft_version: publication.draft_version,
    content: {
      modules: [{ ...content.modules[0], title: draftTitle }],
    },
  });
  expect(nextDraft.draft_content.modules[0].title).toBe(draftTitle);

  const workspace = `/courses/${run}/workspace#course-curriculum`;
  await login(page, manager.email);
  await page.goto(workspace);
  const curriculum = page.locator("#course-curriculum");
  await expect(
    curriculum.getByText("Veröffentlicht · Fassung 1", { exact: true }),
  ).toBeVisible();
  await expect(
    curriculum.getByRole("heading", { name: originalTitle }),
  ).toBeVisible();
  await expect(curriculum.getByText(draftTitle, { exact: true })).toHaveCount(
    0,
  );
  await expect(
    curriculum.getByRole("button", { name: "Teilnehmendenvorschau" }),
  ).toHaveCount(0);
  await expect(
    curriculum.getByRole("button", { name: "Entwurf freigeben" }),
  ).toHaveCount(0);

  const learnerState = await read();
  expect(learnerState.published_content.modules[0].title).toBe(moduleTitle);
  expect(learnerState.draft_content).toBeNull();
  expect(learnerState.versions).toEqual([]);
  expect(JSON.stringify(learnerState)).not.toContain(archivedTitle);
  expect(JSON.stringify(learnerState)).not.toContain(draftTitle);
  expect(learnerState.published_content.modules[1].title).toBe(destination);
  const [originalModule, destinationModule] =
    learnerState.published_content.modules;
  expect(originalModule.lessons).toHaveLength(1);
  expect(destinationModule.lessons).toHaveLength(1);
  expect(destinationModule.lessons[0].id).not.toBe(
    originalModule.lessons[0].id,
  );
  expect(destinationModule.lessons[0].body).toEqual(
    originalModule.lessons[0].body,
  );

  const context = await browser.newContext({
    baseURL,
    viewport: info.project.use.viewport,
    isMobile: info.project.use.isMobile,
    hasTouch: info.project.use.hasTouch,
  });
  try {
    const learnerPage = await context.newPage();
    await login(learnerPage, learner.email, /\/learning$/);
    await learnerPage.goto(workspace);
    await expect(
      learnerPage.getByRole("heading", { name: moduleTitle }),
    ).toBeVisible();
    await expect(
      learnerPage.getByRole("heading", { name: originalTitle }),
    ).toBeVisible();
    await expect(
      learnerPage.getByText(lessonText, { exact: true }),
    ).toHaveCount(2);
    await expect(
      learnerPage.getByRole("heading", { name: copyTitle }),
    ).toBeVisible();
    await expect(
      learnerPage.getByRole("heading", { name: archivedTitle }),
    ).toHaveCount(0);
    await expect(
      learnerPage.getByText(draftTitle, { exact: true }),
    ).toHaveCount(0);
    await expect(
      learnerPage.getByRole("button", { name: "Entwurf speichern" }),
    ).toHaveCount(0);
    await expect(
      learnerPage.getByRole("button", { name: "Veröffentlichen" }),
    ).toHaveCount(0);
  } finally {
    await context.close();
  }
});
