/** Verify first-visit language and native pointer/keyboard selection on a course card. */
import {expect, test} from "@playwright/test";
import {randomUUID} from "node:crypto";
import {actor, api, checked, login} from "./helpers/accounts-support";

test.describe("first visit", () => {
    test.use({storageState: {cookies: [], origins: []}});

    test("starts in English and remembers German after a language switch", async ({page}) => {
        await page.goto("/login");
        await expect(page.locator("html")).toHaveAttribute("lang", "en");
        await expect(page.getByRole("button", {name: "Sign in", exact: true})).toBeVisible();
        await page.getByLabel("Language", {exact: true}).selectOption("de");
        await expect(page.getByRole("button", {name: "Anmelden", exact: true})).toBeVisible();
        await page.reload();
        await expect(page.locator("html")).toHaveAttribute("lang", "de");
    });
});

test("clicks the course card to show its check without changing the details action", async ({page}) => {
    const admin = await actor("Fictional course selection administrator", "admin");
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    const template = randomUUID(), run = randomUUID();
    const title = `Fictional selectable course ${run.slice(0, 8)}`;
    await checked(service.from("course_templates").insert({id: template, title}));
    await checked(service.from("course_runs").insert({id: run, template_id: template, published: true}));
    await login(page, admin.email);
    await page.goto("/courses");
    await page.getByRole("searchbox", {name: "Suchen", exact: true}).fill(title);
    const tile = page.getByRole("article").filter({has: page.getByRole("heading", {name: title, exact: true})});
    const check = tile.getByRole("checkbox");
    const marker = tile.locator(".course-tile-check");
    await expect(marker).toBeHidden();
    await tile.scrollIntoViewIfNeeded();
    const bounds = await tile.boundingBox();
    if (!bounds) throw new Error("Expected the course tile to be visible");
    await page.mouse.click(bounds.x + bounds.width / 2, bounds.y + 20);
    await expect(check).toBeChecked();
    await expect(marker).toBeVisible();
    await check.press("Space");
    await expect(check).not.toBeChecked();
    await expect(marker).toBeHidden();
    await tile.locator(".course-card-actions button").first().click();
    await expect(page.getByRole("dialog")).toBeVisible();
});
