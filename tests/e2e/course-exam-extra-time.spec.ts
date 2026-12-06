/** The timed exam window is read from the real authenticated course service. */
import { randomUUID } from "node:crypto";
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { DateTime } from "luxon";
import { enablePremiumAndLinkParticipant } from "../../scripts/testing/company-participant.mjs";
import { actor, api, checked, login } from "./helpers/accounts-support";

test.skip(
  process.env.PORTAL_TEST_MODE !== "1",
  "Exam time fixtures require isolated services.",
);

test("management assigns an individual exam time allowance and the learner receives the effective deadline", async ({
  page,
}) => {
  test.setTimeout(90_000);
  const manager = await actor("Fictional exam manager", "admin");
  const company = await actor("Fictional exam organisation contact", "client");
  const learner = await actor(
    "Fictional examination participant",
    "participant",
  );
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const signIn = async (email: string) => {
    const client = api(process.env.SUPABASE_ANON_KEY!);
    await checked(
      client.auth.signInWithPassword({
        email,
        password: process.env.E2E_PASSWORD!,
      }),
    );
    return client;
  };
  const [managerClient, companyClient, learnerClient] = await Promise.all([
    signIn(manager.email),
    signIn(company.email),
    signIn(learner.email),
  ]);
  const [organisation, template, run, unconfigured] = Array.from(
    { length: 4 },
    randomUUID,
  );
  const suffix = randomUUID().slice(0, 8);
  const examTitle = `Fictional timed exam ${suffix}`;
  const unconfiguredTitle = `Fictional exam-free course ${suffix}`;
  const now = Date.now();
  const at = (minutes: number) =>
    new Date(now + minutes * 60_000).toISOString();
  await checked(
    service.from("organisations").insert({
      id: organisation,
      name: `Fictional exam organisation ${suffix}`,
    }),
  );
  await checked(
    service
      .from("client_organisation_memberships")
      .insert({ user_id: company.id, organisation_id: organisation }),
  );
  await checked(
    service.from("course_templates").insert([
      { id: template, title: `Fictional exam course ${suffix}` },
      { id: unconfigured, title: unconfiguredTitle },
    ]),
  );
  await checked(
    service.from("course_runs").insert(
      [run, unconfigured].map((id) => ({
        id,
        template_id: id === run ? template : unconfigured,
        organisation_id: organisation,
        time_zone: "Australia/Brisbane",
        published: true,
      })),
    ),
  );
  await checked(
    service
      .from("course_sessions")
      .insert({ course_run_id: run, starts_at: at(-20), ends_at: at(120) }),
  );
  await enablePremiumAndLinkParticipant({
    admin: { ...manager, client: managerClient },
    company: { ...company, client: companyClient },
    learner: { ...learner, client: learnerClient },
    organisation,
    service,
    checked,
  });
  await checked(
    managerClient.rpc("manage_course_enrolment", {
      p_course_run_id: run,
      p_user_id: learner.id,
      p_status: "enrolled",
    }),
  );
  await login(page, manager.email);
  await page.goto(
    `/courses/${unconfigured}/workspace?legacy=learning#course-exam`,
  );
  await expect(
    page.getByRole("heading", { name: unconfiguredTitle }),
  ).toBeVisible();
  await expect(page.getByRole("heading", { name: "Klausuren" })).toBeVisible();
  await page.getByText("PDF-Klausur", { exact: true }).click();
  await expect(page.getByLabel("Klausurname", { exact: true })).toHaveValue("");

  await page.goto(`/courses/${run}/workspace#course-exam`);
  await page.getByText("PDF-Klausur", { exact: true }).click();
  const local = (minutes: number) =>
    DateTime.fromISO(at(minutes), {
      zone: "Australia/Brisbane",
    }).toFormat("yyyy-MM-dd'T'HH:mm");
  await page.getByLabel("Klausurname", { exact: true }).fill(examTitle);
  await page
    .getByLabel("Ankündigung sichtbar ab", { exact: true })
    .fill(local(-15));
  await page.getByLabel("Bearbeitung beginnt", { exact: true }).fill(local(30));
  await page.getByLabel("Abgabeschluss", { exact: true }).fill(local(60));
  await page.getByLabel("Bestanden ab (%)", { exact: true }).fill("60");
  await page.getByRole("button", { name: "Zeitfenster speichern" }).click();
  const panel = page.getByRole("region", {
    name: "Individuelle Bearbeitungszeit",
  });
  await panel.getByLabel("Teilnehmende Person").selectOption(learner.id);
  await panel.getByLabel("Zusätzliche Minuten").fill("30");
  await panel
    .getByRole("button", { name: "Bearbeitungszeit speichern" })
    .click();
  await expect(panel.getByText("Gespeichert.", { exact: true })).toBeVisible();
  const a11y = await new AxeBuilder({ page })
    .include(
      `[aria-labelledby=${JSON.stringify(await panel.getAttribute("aria-labelledby"))}]`,
    )
    .withTags(["wcag2a", "wcag2aa", "wcag21aa"])
    .analyze();
  expect(a11y.violations).toEqual([]);

  const state = await checked(
    learnerClient.rpc("course_exam_state", { p_run_id: run }),
    { requireData: true },
  );
  expect(state.title).toBe(examTitle);
  expect(state.rows).toEqual([]);
  expect(state.can_set_extra_time).toBe(false);
  expect(Date.parse(state.learner_ends_at) - Date.parse(state.ends_at)).toBe(
    30 * 60_000,
  );
  const write = await learnerClient.rpc("set_course_exam_extra_time", {
    p_run_id: run,
    p_participant_id: learner.id,
    p_extra_minutes: 60,
    p_expected_revision: 1,
  });
  expect(write.error?.code).toBe("42501");
});
