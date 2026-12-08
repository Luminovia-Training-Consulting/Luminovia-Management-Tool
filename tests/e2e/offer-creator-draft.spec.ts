/** Verify incomplete offer recovery and confirmation in the real desktop and mobile application. */
import { selectPortalPreference } from "./helpers/preferences";
import { expect, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { actor, api, checked, login } from "./helpers/accounts-support";

test("recovers a lost offer save receipt, restores newer edits and confirms once", async ({
  page,
}) => {
  const container = process.env.PORTAL_DB_CONTAINER;
  if (
    process.env.PORTAL_TEST_MODE !== "1" ||
    !container ||
    !/^supabase_db_luminovia-portal-test-[a-f0-9]+$/.test(container)
  )
    throw new Error("Offer fixtures require the owned disposable portal");
  const manager = await actor("Fictional draft editor", "management");
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const title =
    "Fictional long-running teaching offer for multiple departments " +
    randomUUID();
  try {
    await login(page, manager.email);
    await selectPortalPreference(page, "language", "de");
    await selectPortalPreference(page, "theme", "dark");
    await page.goto("/admin?create=job");

    // Let Supabase commit the first save but drop its response in this browser.
    const draftAction = "**/rest/v1/rpc/training_offer_creator_draft_action";
    let receiptDropped = false;
    await page.route(draftAction, async (route) => {
      if (
        receiptDropped ||
        route.request().postDataJSON()?.p_action !== "save"
      ) {
        await route.continue();
        return;
      }
      const receipt = await route.fetch();
      expect(receipt.ok()).toBe(true);
      receiptDropped = true;
      await route.abort("connectionreset");
    });
    await page.getByLabel("Titel der Stellenanzeige", { exact: true }).fill(title);
    const description = page.getByLabel("Beschreibung", { exact: true });
    await description.fill("First description with a lost receipt.");
    await expect(
      page.getByText(/Der Vorgang konnte nicht bestätigt werden/),
    ).toBeVisible();
    expect(receiptDropped).toBe(true);
    await page.unroute(draftAction);

    await description.fill("Recover the exact unsent description.");
    await expect(
      page.getByText("Entwurf auf dem Server gespeichert."),
    ).toBeVisible();
    expect(
      await checked(service.from("jobs").select("id").eq("title", title)),
    ).toEqual([]);

    await page.reload();
    await page
      .getByRole("button", { name: "Gespeicherte Angebotsentwürfe" })
      .click();
    const library = page.getByRole("dialog", {
      name: "Gespeicherte Angebotsentwürfe",
    });
    const draftRow = library.getByRole("listitem").filter({ hasText: title });
    await expect(draftRow).toBeVisible();
    const resumeDraft = draftRow.getByRole("button", {
      name: "Weiterbearbeiten",
    });
    await expect
      .poll(async () => {
        const heading = await draftRow.getByText(title).boundingBox();
        const action = await resumeDraft.boundingBox();
        if (!heading || !action) return false;
        return (
          action.y >= heading.y + heading.height + 8 &&
          action.height >= 44 &&
          Math.abs(action.x - heading.x) <= 1
        );
      })
      .toBe(true);
    await expect
      .poll(() =>
        library.evaluate(
          (element) => element.scrollWidth <= element.clientWidth + 1,
        ),
      )
      .toBe(true);
    await resumeDraft.click();
    await expect(page.getByLabel("Titel der Stellenanzeige", { exact: true })).toHaveValue(title);
    await expect(page.getByLabel("Beschreibung", { exact: true })).toHaveValue(
      "Recover the exact unsent description.",
    );

    // Two real editors of the same draft must keep the second tab's saved
    // revision and the first tab's local input when a reload fails.
    const other = await page.context().newPage();
    await other.goto("/admin?create=job");
    await other
      .getByRole("button", { name: "Gespeicherte Angebotsentwürfe" })
      .click();
    await other
      .getByRole("listitem")
      .filter({ hasText: title })
      .getByRole("button", { name: "Weiterbearbeiten" })
      .click();
    const otherDescription = other.getByLabel("Beschreibung", { exact: true });
    await expect(otherDescription).toHaveValue(
      "Recover the exact unsent description.",
    );
    await otherDescription.fill("Saved from the second tab.");
    await expect(
      other.getByText("Entwurf auf dem Server gespeichert."),
    ).toBeVisible();
    await other.close();
    await description.fill("Unsaved input from the first tab.");
    const reloadRevision = page.getByRole("button", {
      name: "Gespeicherten Stand laden",
    });
    await expect(reloadRevision).toBeVisible();
    const draftRead = "**/rest/v1/rpc/training_offer_creator_drafts";
    await page.route(draftRead, (route) => route.abort("connectionreset"));
    await reloadRevision.click();
    await expect(
      page.getByText(/Der gespeicherte Stand konnte nicht geladen werden/),
    ).toBeVisible();
    await expect(description).toHaveValue("Unsaved input from the first tab.");
    await page.unroute(draftRead);
    await reloadRevision.click();
    await expect(description).toHaveValue("Saved from the second tab.");

    await page
      .getByLabel("Unternehmen", { exact: true })
      .fill("Fictional training company");
    await page
      .getByLabel("Konditionen", { exact: true })
      .fill("Fictional reviewed terms");
    await page.getByRole("button", { name: "Weiter", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Besetzung und Vergütung" }))
      .toBeVisible();
    await expect(page.getByLabel("Plattformanteil für diesen Auftrag (%)", { exact: true })).toHaveValue("50");
    await page.getByLabel("Voller Auftragspreis gesamt", { exact: true }).fill("2000");
    await page.getByRole("button", { name: "Weiter", exact: true }).click();
    await page
      .getByRole("button", { name: "Auftragsentwurf speichern", exact: true })
      .click();
    await expect(page.getByText(/Als Entwurf gespeichert\. Du kannst/)).toBeVisible();
    const jobs = await checked(
      service.from("jobs").select("id,status").eq("title", title),
    );
    expect(jobs).toEqual([{ id: expect.any(String), status: "draft" }]);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
    ).toBe(true);
  } finally {
    // Remove the fictional commercial draft's linked request and commission
    // first so their restricting foreign keys do not mask the browser outcome.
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
        delete from private.training_offer_creator_drafts where owner_id='${manager.id}';
        delete from private.job_lifecycle_requests where actor_id='${manager.id}';
        delete from private.client_course_requests where job_id in (
          select id from public.jobs where created_by='${manager.id}' and title='${title}'
        );
        delete from private.job_commission_offers where job_id in (
          select id from public.jobs where created_by='${manager.id}' and title='${title}'
        );
        delete from public.jobs where created_by='${manager.id}' and title='${title}';
        commit;`,
      },
    );
    await checked(service.auth.admin.deleteUser(manager.id));
  }
});

test("keeps the course creator open until the user confirms closing unsaved edits", async ({
  page,
  context,
}) => {
  const manager = await actor("Fictional course editor", "management");
  await login(page, manager.email);
  await selectPortalPreference(page, "language", "de");
  await page.goto(`/courses?creator=${randomUUID()}&startCreator=1`);
  const creator = page.getByRole("dialog", {
    name: "Kurs- und Auftragsassistent starten",
  });
  const title = creator.getByRole("textbox", { name: "Titel", exact: true });
  const autosave = creator.getByText("Änderungen werden automatisch gespeichert.");
  await expect(autosave).toBeVisible();
  await context.setOffline(true);
  try {
    await expect(creator.getByText(/Offline. Änderungen können derzeit/)).toBeVisible();
    await title.fill("Fictional unsaved course");
    await creator.getByRole("button", { name: "Schließen" }).click();
    const confirmation = page.getByRole("dialog", {
      name: "Kursassistent schließen?",
    });
    await confirmation
      .getByRole("button", { name: "Weiterbearbeiten" })
      .click();
    await expect(title).toHaveValue("Fictional unsaved course");
    await creator.getByRole("button", { name: "Schließen" }).click();
    await confirmation
      .getByRole("button", { name: "Trotzdem schließen" })
      .click();
    await expect(creator).toHaveCount(0);
    await expect(page).not.toHaveURL(/creator=/);
  } finally {
    await context.setOffline(false);
  }
});
