/** Verify first-visit language and pointer/keyboard selection of a course on staff course cards. */
import { selectPortalPreference } from "./helpers/preferences";
import {expect, test} from "@playwright/test";
import {randomUUID} from "node:crypto";
import {actor, api, checked, login} from "./helpers/accounts-support";

test.describe("first visit", () => {
    test.use({storageState: {cookies: [], origins: []}});

    test("starts in English and remembers German after a language switch", async ({page}) => {
        await page.goto("/login");
        await expect(page.locator("html")).toHaveAttribute("lang", "en");
        await expect(page.getByRole("button", {name: "Sign in", exact: true})).toBeVisible();
        await selectPortalPreference(page, "language", "de");
        await expect(page.getByRole("button", {name: "Anmelden", exact: true})).toBeVisible();
        await page.reload();
        await expect(page.locator("html")).toHaveAttribute("lang", "de");
    });
});

test("selects a course card with its checkbox and opens the course separately", async ({page}) => {
    const admin = await actor("Fictional course selection administrator", "admin");
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const template = randomUUID(), run = randomUUID();
    const title = `Fictional selectable course ${run.slice(0, 8)}`;
    await checked(service.from("course_templates").insert({id: template, title}));
    await checked(service.from("course_runs").insert({id: run, template_id: template, published: true}));
    await login(page, admin.email);
    await page.goto("/courses");
    await page.getByRole("searchbox", {name: "Suchen", exact: true}).fill(title);
    const row = page.getByRole("article").filter({has: page.getByRole("heading", {name: title, exact: true})});
    await expect(row.getByText("Keine Ausschreibung angelegt", {exact: true})).toBeVisible();
    await expect(row.getByRole("link", {name: "Auftrag ansehen", exact: true})).toHaveCount(0);
    const check = row.getByRole("checkbox");
    await expect(check).not.toBeChecked();
    await check.check();
    await expect(check).toBeChecked();
    await check.press("Space");
    await expect(check).not.toBeChecked();
    await row.getByRole("link", {name: "Kurs ansehen", exact: true}).click();
    await expect(page.getByRole("dialog")).toBeVisible();
});
