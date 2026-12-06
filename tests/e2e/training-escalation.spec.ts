/** Exercise the actual Control Center task handoff in both browser layouts. */
import { selectPortalPreference } from "./helpers/preferences";
import { expect, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { actor, api, checked, login } from "./helpers/accounts-support";

test("delegates a staffing issue and opens the shared task after a reload", async ({
  page,
}) => {
  const container = process.env.PORTAL_DB_CONTAINER;
  if (
    process.env.PORTAL_TEST_MODE !== "1" ||
    !container ||
    !/^supabase_db_luminovia-portal-test-[a-f0-9]+$/.test(container)
  ) {
    throw new Error("Escalation fixtures require the owned disposable portal");
  }
  const owner = await actor("Fictional training manager", "admin");
  const reviewer = await actor("Fictional training reviewer", "management");
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const template = randomUUID();
  const course = randomUUID();
  const title = `Fictional staffing review ${course.slice(0, 8)}`;
  const start = Date.now() + 25 * 3_600_000;
  const deadline = new Date(start - 3_600_000).toISOString().slice(0, 16);
  try {
    await checked(
      service.from("profiles").update({ time_zone: "UTC" }).eq("id", owner.id),
    );
    await checked(
      service.from("course_templates").insert({ id: template, title }),
    );
    await checked(
      service
        .from("course_runs")
        .insert({ id: course, template_id: template, published: true }),
    );
    await checked(
      service.from("course_sessions").insert({
        course_run_id: course,
        starts_at: new Date(start).toISOString(),
        ends_at: new Date(start + 3_600_000).toISOString(),
      }),
    );
    await login(page, owner.email);
    await selectPortalPreference(page, "language", "de");
    await selectPortalPreference(page, "theme", "dark");
    await page.goto("/control-center");
    await page.getByText("Zeitraum ändern", { exact: true }).click();
    const period = page.locator(".finance-period");
    const from = period.getByLabel("Zeitraum von", { exact: true });
    const until = period.getByLabel("Zeitraum bis (ausschließlich)", {
      exact: true,
    });
    const originalFrom = await from.inputValue();
    const originalUntil = await until.inputValue();
    const applied = period.getByRole("status");
    const originalPeriod = await applied.innerText();

    await until.fill(originalFrom);
    await period.getByRole("button", { name: "Zeitraum anzeigen" }).click();
    await expect(until).toBeFocused();
    await expect(period.getByRole("alert")).toContainText("höchstens 93 Tagen");
    await expect(applied).toContainText(originalPeriod);
    await expect(applied).toContainText("Änderung noch nicht übernommen");
    await period
      .getByRole("button", { name: "Datumseingaben zurücksetzen" })
      .click();
    await expect(from).toBeFocused();
    await expect(until).toHaveValue(originalUntil);
    await expect(applied).toHaveText(originalPeriod);

    await from.fill("2026-03-02");
    await until.fill("2026-03-05");
    const filtered = page.waitForResponse(
      (response) =>
        response.url().endsWith("/rest/v1/rpc/control_center") &&
        response.request().postDataJSON().p_from === "2026-03-02",
    );
    await period.getByRole("button", { name: "Zeitraum anzeigen" }).click();
    expect((await filtered).ok()).toBe(true);
    await expect(applied).not.toContainText("Änderung noch nicht übernommen");
    await expect(applied).not.toHaveText(originalPeriod);

    await from.fill(originalFrom);
    await until.fill(originalUntil);
    await period.getByRole("button", { name: "Zeitraum anzeigen" }).click();
    await period.getByRole("button", { name: "Zeitraum anzeigen" }).press("Escape");

    await page
      .getByText("Kursbetrieb und Forderungen", { exact: true })
      .click();
    await page
      .getByRole("button", {
        name: new RegExp(title + " eskalieren.*Besetzung"),
      })
      .click();
    const dialog = page.getByRole("dialog", { name: "Eskalieren" });
    await dialog
      .getByLabel("Zuständig", { exact: true })
      .selectOption(reviewer.id);
    const dueField = dialog.getByLabel("Frist (UTC)", { exact: true });
    const expiring = Date.now() + 5 * 60_000;
    await dueField.fill(new Date(expiring).toISOString().slice(0, 16));
    await dialog
      .getByLabel("Nächster Schritt", { exact: true })
      .fill("Vertretung für den Kursstart abstimmen");
    const submit = dialog.getByRole("button", {
      name: "Eskalieren",
      exact: true,
    });
    await expect(submit).toBeEnabled();
    const requests: string[] = [];
    page.on("request", (request) => {
      if (request.url().endsWith("/rest/v1/rpc/escalate_training_issue"))
        requests.push(request.url());
    });
    // Move only the browser clock beyond the entered deadline. The test's
    // real database clock and the user's session remain valid.
    await page.clock.setFixedTime(new Date(expiring + 60_000));
    await submit.click();
    await expect(dueField).toHaveAttribute("aria-invalid", "true");
    await expect(submit).toBeDisabled();
    expect(requests).toHaveLength(0);
    await page.clock.setFixedTime(new Date());
    await dueField.fill(deadline);
    await submit.click();
    const link = page
      .getByRole("listitem")
      .filter({ has: page.getByRole("link", { name: title, exact: true }) })
      .filter({ hasText: "Besetzung unvollständig" })
      .getByRole("link", { name: "Aufgabe ansehen" });
    await expect(link).toHaveAttribute("href", /^\/workbench\?escalation=/);
    const target = await link.getAttribute("href");
    await page.reload();
    await page
      .getByText("Kursbetrieb und Forderungen", { exact: true })
      .click();
    await expect(link).toHaveAttribute("href", target!);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
    ).toBe(true);
    await link.click();
    await expect(
      page.getByText("Vertretung für den Kursstart abstimmen", {
        exact: false,
      }),
    ).toBeVisible();
    await page.getByRole("button", { name: "In Arbeit nehmen" }).click();
    await expect(
      page.getByText("Status gespeichert.", { exact: true }),
    ).toBeVisible();
  } finally {
    execFileSync(
      "docker",
      [
        "exec",
        "-i",
        container,
        "psql",
        "-U",
        "postgres",
        "-d",
        "postgres",
        "-X",
        "-q",
        "-v",
        "ON_ERROR_STOP=1",
      ],
      {
        input: `begin;
        delete from public.notifications where user_id='${reviewer.id}' and kind='task_assigned';
        delete from private.work_task_history where task_id in (select id from private.work_tasks where creator_id='${owner.id}');
        delete from private.work_tasks where creator_id='${owner.id}';
        delete from public.course_sessions where course_run_id='${course}';
        delete from public.course_runs where id='${course}';
        delete from public.course_templates where id='${template}';
        commit;`,
      },
    );
    await checked(service.auth.admin.deleteUser(owner.id));
    await checked(service.auth.admin.deleteUser(reviewer.id));
  }
});
