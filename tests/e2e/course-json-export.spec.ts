/**
 * Playwright acceptance tests for configurable course JSON export and role isolation.
 * Requires the isolated local ./portal test environment (PORTAL_TEST_MODE=1).
 */
import { expect, test, type Download, type Page } from "@playwright/test";
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import {
  actor,
  api,
  bookableLecturer,
  checked,
  login,
  signOut,
} from "./helpers/accounts-support";

test.skip(
  process.env.PORTAL_TEST_MODE !== "1",
  "Course JSON export acceptance uses isolated fixtures.",
);

async function readDownloadedJson(download: Download) {
  const path = await download.path();
  expect(path).not.toBeNull();
  return JSON.parse(await readFile(path!, "utf8")) as Record<string, unknown>;
}

async function openExportDialog(page: Page) {
  const dialog = page.getByRole("dialog", {
    name: "Kurse als JSON exportieren",
    exact: true,
  });
  await page
    .getByRole("button", { name: "JSON exportieren", exact: true })
    .click();
  await expect(dialog).toBeVisible();
  return dialog;
}

async function triggerDownload(
  page: Page,
  dialog: ReturnType<Page["getByRole"]>,
) {
  const pending = page.waitForEvent("download");
  await dialog
    .getByRole("button", { name: "Export starten", exact: true })
    .click();
  const download = await pending;
  const payload = await readDownloadedJson(download);
  return { filename: download.suggestedFilename(), payload };
}

test("admin exports all active courses, drafts, booked courses and a single course", async ({
  page,
}) => {
  test.setTimeout(90_000);
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const admin = await actor("Fictional JSON export admin", "admin");
  const lecturer = await bookableLecturer("Fictional JSON export lecturer");

  const companyId = randomUUID();
  const draftTemplateId = randomUUID();
  const bookedTemplateId = randomUUID();
  const draftRunId = randomUUID();
  const bookedRunId = randomUUID();
  const bookedJobId = randomUUID();
  const suffix = companyId.slice(0, 8);
  const draftTitle = `Fictional export draft ${suffix}`;
  const bookedTitle = `Fictional export booked ${suffix}`;

  await checked(
    service
      .from("organisations")
      .insert({ id: companyId, name: `Fictional export org ${suffix}` }),
  );
  await checked(
    service.from("course_templates").insert([
      {
        id: draftTemplateId,
        owner_organisation_id: companyId,
        title: draftTitle,
        description: "Unscheduled draft fixture",
      },
      {
        id: bookedTemplateId,
        owner_organisation_id: companyId,
        title: bookedTitle,
        description: "Booked course fixture",
      },
    ]),
  );
  await checked(
    service.from("course_runs").insert([
      {
        id: draftRunId,
        template_id: draftTemplateId,
        organisation_id: companyId,
        time_zone: "Europe/Berlin",
        delivery_type: "online",
        published: false,
      },
      {
        id: bookedRunId,
        template_id: bookedTemplateId,
        organisation_id: companyId,
        time_zone: "Europe/Berlin",
        delivery_type: "online",
        published: true,
      },
    ]),
  );
  const startsAt = "2031-04-10T08:00:00Z";
  const endsAt = "2031-04-10T12:00:00Z";
  await checked(
    service.from("course_sessions").insert({
      course_run_id: bookedRunId,
      starts_at: startsAt,
      ends_at: endsAt,
    }),
  );
  await checked(
    service.from("jobs").insert({
      id: bookedJobId,
      course_run_id: bookedRunId,
      title: bookedTitle,
      customer_name: "Export Test Co A",
      delivery_type: "online",
      time_zone: "Europe/Berlin",
      description: "Booked export job",
      terms: "Fictional terms",
      status: "filled",
      amount: 0,
      total_amount: 0,
      currency: "EUR",
      rate_unit: "fixed_total",
      company_internal: false,
    }),
  );
  await checked(
    service.from("job_sessions").insert({
      job_id: bookedJobId,
      starts_at: startsAt,
      ends_at: endsAt,
    }),
  );
  await checked(
    service.from("job_claims").insert({
      job_id: bookedJobId,
      lecturer_id: lecturer.id,
      idempotency_key: randomUUID(),
      amount: 0,
      total_amount: 0,
      currency: "EUR",
      rate_unit: "fixed_total",
      terms: "Fictional terms",
      terms_version: 1,
    }),
  );

  await login(page, admin.email);
  await page.goto("/courses");
  await page
    .getByRole("button", { name: "Planung und Import", exact: true })
    .click();

  const dialog = await openExportDialog(page);
  // 1) Export all active courses matching this company
  await dialog
    .getByLabel("Unternehmen", { exact: true })
    .selectOption(companyId);
  const allResult = await triggerDownload(page, dialog);
  expect(allResult.filename).toMatch(
    /^luminovia-kurse-export-\d{4}-\d{2}-\d{2}\.json$/,
  );
  expect(allResult.payload.format).toBe("luminovia.course.export");
  expect(allResult.payload.scope).toBe("management");
  const allCourses = allResult.payload.courses as {
    id: string;
    scheduled: boolean;
  }[];
  expect(allCourses.map((c) => c.id)).toEqual(
    expect.arrayContaining([draftRunId, bookedRunId]),
  );

  // 2) Export drafts only (0-session draft)
  await dialog
    .getByLabel("Status", { exact: true })
    .selectOption("unpublished");
  const draftResult = await triggerDownload(page, dialog);
  const draftCourses = draftResult.payload.courses as {
    id: string;
    scheduled: boolean;
    draft?: { run: { sessions: unknown[] } };
  }[];
  expect(draftCourses).toHaveLength(1);
  expect(draftCourses[0].id).toBe(draftRunId);
  expect(draftCourses[0].scheduled).toBe(false);
  expect(draftCourses[0].draft?.run.sessions).toEqual([]);

  // 3) Export booked/assigned only
  await dialog
    .getByLabel("Status", { exact: true })
    .selectOption("filledOffer");
  const bookedResult = await triggerDownload(page, dialog);
  const bookedCourses = bookedResult.payload.courses as {
    id: string;
    scheduled: boolean;
  }[];
  expect(bookedCourses).toHaveLength(1);
  expect(bookedCourses[0].id).toBe(bookedRunId);
  expect(bookedCourses[0].scheduled).toBe(true);

  // 4) Manual single-course selection
  await dialog
    .getByRole("button", { name: "Einzelne Kurse auswählen", exact: true })
    .click();
  await dialog.getByLabel("Suche", { exact: true }).fill(bookedTitle);
  await dialog.getByLabel(new RegExp(bookedTitle)).check();
  const singleResult = await triggerDownload(page, dialog);
  expect(singleResult.filename).toBe(`${bookedTitle}-export.json`);
  expect(singleResult.payload.courses as unknown[]).toHaveLength(1);

  await page.keyboard.press("Escape");
  await expect(dialog).not.toBeVisible();
  await signOut(page);
});

test("company account exports only its own non-archived data without pricing or course_json_export", async ({
  page,
}) => {
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const { data: usersData } = await service.auth.admin.listUsers({
    perPage: 1000,
  });
  const companyUser = usersData?.users.find(
    (user) => user.email === "client@example.invalid",
  );
  test.skip(!companyUser, "Seeded client@example.invalid account is absent.");

  let forbiddenExportCalls = 0;
  await page.route("**/rest/v1/rpc/course_json_export*", async (route) => {
    forbiddenExportCalls++;
    await route.abort();
  });

  await login(page, "client@example.invalid");
  await page.goto("/courses");
  await page
    .getByRole("button", { name: "Planung und Import", exact: true })
    .click();
  const dialog = await openExportDialog(page);
  await expect(dialog.getByLabel("Auftragsdaten einschließen")).toHaveCount(0);
  await expect(dialog.getByLabel("Planungsbudget einschließen")).toHaveCount(0);
  await expect(
    dialog.getByRole("option", { name: "Nur archivierte Kurse" }),
  ).toHaveCount(0);

  const exportButton = dialog.getByRole("button", {
    name: "Export starten",
    exact: true,
  });
  if (await exportButton.isEnabled()) {
    const result = await triggerDownload(page, dialog);
    expect(result.payload.format).toBe("luminovia.course.export");
    expect(result.payload.scope).toBe("company");
    const serialized = JSON.stringify(result.payload);
    expect(serialized).not.toContain("planning_budget");
    expect(serialized).not.toContain("platform_percent");
    expect(serialized).not.toContain('"pricing"');
  }
  expect(forbiddenExportCalls).toBe(0);
});

test("lecturer sees export directly without planning drawer and receives strictly redacted course views", async ({
  page,
}) => {
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const { data: usersData } = await service.auth.admin.listUsers({
    perPage: 1000,
  });
  const lecturerUser = usersData?.users.find(
    (user) => user.email === "lecturer01@example.invalid",
  );
  test.skip(
    !lecturerUser,
    "Seeded lecturer01@example.invalid account is absent.",
  );

  let forbiddenExportCalls = 0;
  await page.route("**/rest/v1/rpc/course_json_export*", async (route) => {
    forbiddenExportCalls++;
    await route.abort();
  });

  await login(page, "lecturer01@example.invalid");
  await page.goto("/courses");
  await expect(
    page.getByRole("button", { name: /Planung und Import|Kursplanung/ }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "JSON exportieren", exact: true }),
  ).toBeVisible();
  const dialog = await openExportDialog(page);
  await expect(dialog.getByLabel("Unternehmen")).toHaveCount(0);
  await expect(dialog.getByLabel("Dozierende")).toHaveCount(0);
  await expect(dialog.getByLabel("Kursvorlagen einschließen")).toHaveCount(0);
  await expect(
    dialog.getByRole("option", { name: "Entwürfe und unveröffentlicht" }),
  ).toHaveCount(0);
  await expect(
    dialog.getByRole("option", { name: "Alle inkl. Archiv" }),
  ).toHaveCount(0);

  const exportButton = dialog.getByRole("button", {
    name: "Export starten",
    exact: true,
  });
  if (await exportButton.isEnabled()) {
    const result = await triggerDownload(page, dialog);
    expect(result.payload.format).toBe("luminovia.course.export");
    expect(result.payload.scope).toBe("lecturer");
    expect(result.payload.templates).toEqual([]);
    const courses = result.payload.courses as {
      kind: string;
      view: Record<string, unknown>;
    }[];
    for (const entry of courses) {
      expect(entry.kind).toBe("course_view");
      expect(Object.keys(entry.view).sort()).toEqual([
        "delivery_type",
        "description",
        "ended",
        "id",
        "sessions",
        "syllabus",
        "time_zone",
        "title",
      ]);
    }
  }
  expect(forbiddenExportCalls).toBe(0);
});
