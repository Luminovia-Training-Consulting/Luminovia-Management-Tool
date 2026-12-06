/**
 * Browser checks for language/theme controls when browser storage is blocked.
 * These presentation/error-path checks do not establish backend or manual platform acceptance.
 */
import { selectPortalPreference } from "./helpers/preferences";
import {expect, test} from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";

test.skip(
    process.env.PORTAL_TEST_MODE !== "1",
    "Run through ./portal test in its isolated environment.",
);

test("blocked preference storage still permits boot, language and theme controls", async ({
                                                                                              page,
                                                                                          }, testInfo) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.addInitScript(() => {
        Object.defineProperty(window, "localStorage", {
            configurable: true,
            get() {
                throw new DOMException("Fictional storage denial", "SecurityError");
            },
        });
    });
    await page.goto("/login");
    await expect(
        page.getByRole("button", {name: "Sign in", exact: true}),
    ).toBeVisible();
    await page
        .getByLabel("Email", {exact: true})
        .fill("draft@example.invalid");
    await selectPortalPreference(page, "theme", "dark");
    await selectPortalPreference(page, "language", "de");
    await expect(
        page.getByRole("button", {name: "Anmelden", exact: true}),
    ).toBeVisible();
    await expect(page.getByLabel("E-Mail", {exact: true})).toHaveValue(
        "draft@example.invalid",
    );
    await expect(page.locator("html")).toHaveAttribute("lang", "de");
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    expect(errors).toEqual([]);
    const result = await new AxeBuilder({page})
        .withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"])
        .analyze();
    expect(result.violations.map(({id}) => id)).toEqual([]);
    await page.screenshot({
        path: `.local/screenshots/${testInfo.project.name}-storage-resilience.png`,
        fullPage: true,
    });
});