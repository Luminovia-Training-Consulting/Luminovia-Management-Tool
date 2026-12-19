/** The manager and two independent lecturers share one versioned course schedule. */
import { selectPortalPreference } from "./helpers/preferences";
import {
  expect,
  test,
  type Browser,
  type Page,
  type TestInfo,
} from "@playwright/test";
import { randomUUID } from "node:crypto";
import { DateTime } from "luxon";
import {
  actor,
  api,
  bookableLecturer,
  checked,
  login,
} from "./helpers/accounts-support";

test.skip(
  process.env.PORTAL_TEST_MODE !== "1",
  "Shared schedule writes require the disposable portal test project.",
);

test("staff and both lecturers amend the future of a started shared course", ({
  page,
  browser,
}, testInfo) => sharedSchedule(page, browser, testInfo, "staff"));

test("company proposes shared dates and management coordinates consent", ({
  page,
  browser,
}, testInfo) => sharedSchedule(page, browser, testInfo, "customer"));

async function sharedSchedule(
  page: Page,
  browser: Browser,
  testInfo: TestInfo,
  author: "staff" | "customer",
) {
  test.setTimeout(120_000);
  const manager = await actor("Fictional schedule manager", "admin");
  const first = await bookableLecturer("Fictional first lecturer");
  const second = await bookableLecturer("Fictional second lecturer");
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  async function signedIn(user: { email: string }) {
    const client = api(process.env.SUPABASE_ANON_KEY!);
    await checked(
      client.auth.signInWithPassword({
        email: user.email,
        password: process.env.E2E_PASSWORD!,
      }),
      { requireData: true },
    );
    return client;
  }

  const zone = "Australia/Brisbane";
  const firstStart = DateTime.now()
    .setZone(zone)
    .plus({ days: 60 })
    .startOf("day")
    .set({ hour: 10 });
  const newStart = firstStart.plus({ days: 2 });
  const session = randomUUID();
  const remainingSession = randomUUID();
  const company = randomUUID();
  const template = randomUUID();
  const course = randomUUID();
  const title = `Fictional shared course ${course.slice(0, 8)}`;
  await checked(
    service
      .from("organisations")
      .insert({ id: company, name: "Fictional shared academy" }),
  );
  await checked(
    service.from("course_templates").insert({ id: template, title }),
  );
  await checked(
    service.from("course_runs").insert({
      id: course,
      organisation_id: company,
      template_id: template,
      time_zone: zone,
      published: true,
    }),
  );
  await checked(
    service.from("course_sessions").insert([
      {
        id: session,
        course_run_id: course,
        starts_at: firstStart.toISO(),
        ends_at: firstStart.plus({ hours: 1 }).toISO(),
      },
      {
        id: remainingSession,
        course_run_id: course,
        starts_at: firstStart.plus({ days: 1 }).toISO(),
        ends_at: firstStart.plus({ days: 1, hours: 1 }).toISO(),
      },
    ]),
  );
  const managerApi = await signedIn(manager);
  async function createOffer() {
    const defaults = await checked(
      managerApi.rpc("course_run_job_defaults", { p_course_run_id: course }),
      { requireData: true },
    );
    return await checked(
      managerApi.rpc("create_course_run_job", {
        p_course_run_id: course,
        p_platform_percent: null,
        p_payload: {
          source_revision: defaults.source_revision,
          gross_amount: 300,
          gross_total_amount: 300,
          currency: "AUD",
          rate_unit: "fixed_total",
          status: "published",
          terms: "Retained fictional terms",
          requires_contract: false,
        },
        p_client_id: randomUUID(),
      }),
      { requireData: true },
    );
  }

  const firstApi = await signedIn(first);
  const secondApi = await signedIn(second);
  async function claim(client: typeof firstApi, offer: string) {
    const quote = await checked(client.rpc("job_detail", { p_job_id: offer }), {
      requireData: true,
    });
    const receipt = await checked(
      client.rpc("claim_job", {
        p_job_id: offer,
        p_terms_version: quote.terms_version,
        p_idempotency_key: randomUUID(),
      }),
      { requireData: true },
    );
    expect(receipt.status).toBe("confirmed");
    return receipt.claim_id;
  }
  const firstOffer = await createOffer();
  const firstClaim = await claim(firstApi, firstOffer);
  const secondOffer = await createOffer();
  const secondClaim = await claim(secondApi, secondOffer);
  // Move the fixture clock boundary after the first real claimable session.
  const taught = firstStart.minus({ days: 62 });
  const historical = {
    starts_at: taught.toISO(),
    ends_at: taught.plus({ hours: 1 }).toISO(),
  };
  await checked(
    service.from("course_sessions").update(historical).eq("id", session),
  );
  await checked(
    service
      .from("job_sessions")
      .update(historical)
      .eq("course_session_id", session),
  );
  const historicalAllocations = await checked(
    service
      .from("assignment_sessions")
      .update(historical)
      .in("claim_id", [firstClaim, secondClaim])
      .eq("starts_at", firstStart.toISO())
      .select("id")
      .order("id"),
    { requireData: true },
  );
  expect(historicalAllocations).toHaveLength(2);

  const options = {
    baseURL: process.env.E2E_BASE_URL,
    viewport: testInfo.project.use.viewport,
    isMobile: testInfo.project.use.isMobile,
    hasTouch: testInfo.project.use.hasTouch,
    deviceScaleFactor: testInfo.project.use.deviceScaleFactor,
  };
  const openChanges = async (at: Page, email: string) => {
    await login(at, email);
    await at.goto("/changes");
    if (testInfo.project.use.isMobile) {
      await selectPortalPreference(at, "language", "en");
      await selectPortalPreference(at, "theme", "dark");
    }
  };
  const propose = async (at: Page) => {
    await at
      .getByRole("button", {
        name: /^(Änderungsantrag erstellen|Create change request)$/,
      })
      .click();
    const form = at.getByRole("dialog");
    await form
      .getByLabel(/^(Bestätigter Auftrag|Confirmed assignment)$/)
      .selectOption(firstClaim);
    await expect(
      form.getByText(
        author === "customer"
          ? /^(Schlage neue Termine|Propose new dates)/
          : /^(Beim Einreichen erhält|Submitting sends)/,
      ),
    ).toBeVisible();
    await expect(
      form.getByLabel(/^(Leistungsumfang|Scope of work)$/),
    ).toHaveCount(0);
    await expect(
      form.getByText(/^(Begonnene Termine|Sessions already started)/),
    ).toBeVisible();
    await expect(form.getByLabel(/^(Beginn|Start) 1$/)).toHaveAttribute(
      "readonly",
      "",
    );
    await expect(
      form
        .getByRole("button", { name: /^(Termin entfernen|Remove session)$/ })
        .first(),
    ).toBeDisabled();
    await form
      .getByLabel(/^(Begründung|Reason)$/)
      .fill(
        "Fictional schedule update agreed after participant availability review.",
      );
    await form
      .getByRole("button", { name: /^(Termin hinzufügen|Add session)$/ })
      .click();
    await form
      .getByLabel(/^(Beginn|Start) 3$/)
      .fill(newStart.toFormat("yyyy-MM-dd'T'HH:mm"));
    await form
      .getByLabel(/^(Ende|Finish) 3$/)
      .fill(newStart.plus({ hours: 1 }).toFormat("yyyy-MM-dd'T'HH:mm"));
    await form
      .getByRole("button", {
        name: /^(Entwurf online speichern|Save draft online)$/,
      })
      .click();
    await expect(at).toHaveURL(/\/changes\/[0-9a-f-]+$/);
    const request = at.url();
    await at
      .getByRole("button", {
        name:
          author === "customer"
            ? /^(Zur Prüfung einreichen|Submit for review)$/
            : /^(Zur Zustimmung einreichen|Submit for consent)$/,
      })
      .click();
    return request;
  };

  await openChanges(page, manager.email);
  let initialRequest: string;
  if (author === "customer") {
    const companyContact = await actor("Fictional schedule customer", "client");
    await checked(
      service.from("client_organisation_memberships").insert({
        user_id: companyContact.id,
        organisation_id: company,
      }),
    );
    const companyApi = await signedIn(companyContact);
    const companyContext = await browser.newContext(options);
    try {
      const companyPage = await companyContext.newPage();
      await openChanges(companyPage, companyContact.email);
      // WP1-WP9 removed /changes UI access for non-staff; verify the redirect
      // and exercise the company proposal flow via the native RPCs.
      await expect(companyPage).toHaveURL(/\/$/);
      const changeId = await checked(
        companyApi.rpc("save_assignment_change", {
          p_id: null,
          p_claim_id: firstClaim,
          p_payload: {
            reason:
              "Fictional schedule update agreed after participant availability review.",
            changes: {
              sessions: [
                {
                  starts_at: historical.starts_at,
                  ends_at: historical.ends_at,
                },
                {
                  starts_at: firstStart.plus({ days: 1 }).toISO(),
                  ends_at: firstStart.plus({ days: 1, hours: 1 }).toISO(),
                },
                {
                  starts_at: newStart.toISO(),
                  ends_at: newStart.plus({ hours: 1 }).toISO(),
                },
              ],
            },
          },
          p_expected_version: 0,
          p_request_id: randomUUID(),
        }),
        { requireData: true },
      );
      await checked(
        companyApi.rpc("assignment_change_action", {
          p_id: changeId,
          p_action: "submit",
          p_expected_version: 1,
          p_note: "",
          p_request_id: randomUUID(),
        }),
      );
      const companyDetail = (await checked(
        companyApi.rpc("assignment_changes", { p_id: changeId }),
        { requireData: true },
      )) as unknown[];
      expect(JSON.stringify(companyDetail)).not.toContain(
        "Retained fictional terms",
      );
      initialRequest = `/changes/${changeId}`;
      await page.goto(initialRequest);
      const coordinate = page.getByRole("button", {
        name: /^(Zustimmungen einholen|Request consent)$/,
      });
      await expect(coordinate).toBeDisabled();
      await page
        .getByRole("checkbox", {
          name: /^(Ich habe den Antrag des Unternehmens geprüft|I have reviewed the company request)/,
        })
        .check();
      await coordinate.click();
    } finally {
      await companyContext.close();
    }
  } else {
    initialRequest = await propose(page);
  }
  await expect(
    page.getByRole("status").filter({ hasText: /0 (von|of) 2/ }),
  ).toBeVisible();

  const changes = (await checked(
    managerApi.rpc("assignment_changes", { p_id: null }),
    { requireData: true },
  )) as { id: string; claim_id: string }[];
  const related = changes.find(({ claim_id }) => claim_id === secondClaim);
  expect(related).toBeDefined();

  async function accept(at: typeof page, expectedApprovals: number) {
    await at
      .getByRole("checkbox", { name: /^(Ich habe Original|I have reviewed)/ })
      .check();
    const confirmed = at.waitForResponse(
      (response) =>
        response.url().endsWith("/rpc/assignment_change_action") &&
        response.request().method() === "POST",
    );
    const button = at.getByRole("button", {
      name: /^(Dieser Änderung zustimmen|Accept this amendment)$/,
    });
    await button.click();
    expect((await confirmed).status()).toBe(200);
    await expect(
      at.locator(".changes-decisions").getByText(/^(Erteilt|Granted)$/),
    ).toHaveCount(expectedApprovals);
  }

  await accept(page, 1);
  await page.goto("/changes/" + related!.id);
  await accept(page, 1);
  const lecturerContext = await browser.newContext(options);
  try {
    const lecturerPage = await lecturerContext.newPage();
    await login(lecturerPage, first.email);
    await lecturerPage.goto(initialRequest);
    await expect(lecturerPage).toHaveURL(/\/$/);
    const firstId = initialRequest.split("/").pop()!;
    const firstDetail = (await checked(
      firstApi.rpc("assignment_changes", { p_id: firstId }),
      { requireData: true },
    )) as { version: number }[];
    await checked(
      firstApi.rpc("assignment_change_action", {
        p_id: firstId,
        p_action: "accept",
        p_expected_version: firstDetail[0].version,
        p_note: "",
        p_request_id: randomUUID(),
      }),
    );
    await page.reload();
    await expect(
      page.getByRole("status").filter({ hasText: /1 (von|of) 2/ }),
    ).toBeVisible();
    const apply = page.getByRole("button", {
      name: /^(Angenommene Änderung anwenden|Apply accepted amendment)$/,
    });
    await expect(apply).toHaveCount(0);

    const secondContext = await browser.newContext(options);
    try {
      const secondPage = await secondContext.newPage();
      await login(secondPage, second.email);
      await secondPage.goto("/changes/" + related!.id);
      await expect(secondPage).toHaveURL(/\/$/);
      const secondDetail = (await checked(
        secondApi.rpc("assignment_changes", { p_id: related!.id }),
        { requireData: true },
      )) as { version: number }[];
      await checked(
        secondApi.rpc("assignment_change_action", {
          p_id: related!.id,
          p_action: "accept",
          p_expected_version: secondDetail[0].version,
          p_note: "",
          p_request_id: randomUUID(),
        }),
      );
    } finally {
      await secondContext.close();
    }

    await page.reload();
    await expect(
      page.getByRole("status").filter({ hasText: /2 (von|of) 2/ }),
    ).toBeVisible();
    await apply.click();
    await expect(
      page.getByRole("status").filter({
        hasText: /wurden gemeinsam angewendet|were applied together/,
      }),
    ).toBeVisible();
    const updated = await checked(
      service
        .from("course_sessions")
        .select("id,starts_at")
        .eq("course_run_id", course)
        .order("starts_at"),
      { requireData: true },
    );
    expect(updated).toHaveLength(3);
    expect(updated[0].id).toBe(session);
    expect(Date.parse(updated[0].starts_at)).toBe(taught.toMillis());
    expect(updated[1].id).toBe(remainingSession);
    expect(Date.parse(updated[2].starts_at)).toBe(newStart.toMillis());
    expect(
      await checked(
        service
          .from("assignment_sessions")
          .select("id")
          .in("claim_id", [firstClaim, secondClaim])
          .eq("starts_at", historical.starts_at)
          .is("released_at", null)
          .order("id"),
        { requireData: true },
      ),
    ).toEqual(historicalAllocations);
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(
      await page.evaluate(() => document.documentElement.clientWidth),
    );
    const reconciliationErrors: string[] = [];
    page.on("console", (message) => {
      if (message.type() === "error" && message.text().includes("same key"))
        reconciliationErrors.push(message.text());
    });
    await page.goto("/admin/finance");
    const revenue = page.locator(".platform-revenue");
    const revenueDisclosure = page.locator("summary").filter({
      hasText: /^(Auftragsvolumen & Plattformerlöse|Assignment volume & platform revenue)$/,
    });
    await expect(revenueDisclosure).toBeVisible();
    await expect(revenue).toHaveCount(0);
    await revenueDisclosure.click();
    const revenueFilters = revenue.locator(".result-filter > summary");
    await revenueFilters.click();
    await revenue
      .getByRole("searchbox", {
        name: /^(Aufträge, Unternehmen oder Dozierende suchen|Search assignments, companies or lecturers)$/,
      })
      .fill(title);
    await revenueFilters.click();
    const positionRows = revenue.getByRole("row").filter({
      has: page.locator(
        `a[href="/jobs/${firstOffer}"], a[href="/jobs/${secondOffer}"]`,
      ),
    });
    await expect(positionRows).toHaveCount(2);
    await expect(positionRows.filter({ hasText: first.name })).toHaveCount(1);
    await expect(positionRows.filter({ hasText: second.name })).toHaveCount(1);
    expect(reconciliationErrors).toEqual([]);
  } finally {
    await lecturerContext.close();
  }
}
