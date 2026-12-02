/** Verify the actual light and dark palettes on the main surfaces in both browser layouts. */
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { actor, adminLogin } from "./helpers/accounts-support";

async function cardBackgrounds(cards: Locator, minimum: number) {
    await expect(cards.nth(minimum - 1)).toBeVisible();
    const fills = await cards.evaluateAll((elements) =>
        elements.map((element) => getComputedStyle(element).backgroundColor),
    );
    expect(new Set(fills).size).toBeGreaterThanOrEqual(minimum);
    return fills;
}

async function expectAccessible(page: Page, surface: string, theme: string) {
    await page.evaluate(() => document.fonts.ready);
    const { violations } = await new AxeBuilder({ page })
        .withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"])
        .analyze();
    expect(
        violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target) })),
        `${surface}, ${theme}`,
    ).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
        await page.evaluate(() => innerWidth + 1),
    );
}

test("section colours stay distinct and readable across the workspace in both themes", async ({ page }, testInfo) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    const administrator = await actor("Fictional theme administrator", "admin");
    await adminLogin(page, administrator);
    await page.getByLabel("Sprache", { exact: true }).selectOption("en");
    const themeControl = page.getByLabel("Theme", { exact: true });
    const snapshots: string[][] = [];

    for (const theme of ["light", "dark"]) {
        await page.goto("/");
        await themeControl.selectOption(theme);
        await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
        const shortcuts = page.getByRole("navigation", { name: "Quick links", exact: true });
        const shortcutFills = await cardBackgrounds(shortcuts.getByRole("link"), 4);
        await expectAccessible(page, "Dashboard", theme);
        await page.screenshot({ path: `.local/screenshots/${testInfo.project.name}-theme-dashboard-${theme}.png` });

        await page.goto("/admin");
        const admin = page.getByRole("navigation", { name: "Administration", exact: true });
        await expect(admin.getByRole("link")).toHaveCount(4);
        for (const href of ["/admin/operations", "/admin/directory", "/admin/finance", "/admin/platform"]) {
            await expect(page.locator(`main a[href="${href}"]`)).toHaveCount(1);
        }
        await expectAccessible(page, "Administration", theme);
        await page.screenshot({ path: `.local/screenshots/${testInfo.project.name}-theme-administration-${theme}.png` });
        await admin.getByRole("link", { name: /^Course operations/ }).click();
        const adminFills = await cardBackgrounds(admin.getByRole("link"), 5);
        await expect(admin.getByRole("link", { name: /^Course operations/ })).toHaveAttribute("aria-current", "page");
        await admin.getByRole("link", { name: /^Overview(?: |$)/ }).click();
        await expect(page).toHaveURL(/\/admin$/);

        await page.goto("/assistance");
        const helpSections = page.getByRole("navigation", { name: "Help sections", exact: true });
        const helpSectionFills = await cardBackgrounds(helpSections.getByRole("button"), 2);
        const help = page.getByRole("navigation", { name: "API documentation", exact: true });
        const helpFills = await cardBackgrounds(help.locator("a, button"), 4);
        await help.getByRole("button", { name: /^Solve problems/ }).click();
        await expect(page.getByRole("heading", { name: "Solve problems step by step" })).toBeFocused();
        await expectAccessible(page, "Help and troubleshooting", theme);
        await page.screenshot({ path: `.local/screenshots/${testInfo.project.name}-theme-help-${theme}.png` });

        const support = helpSections.getByRole("button", { name: /^Support(?: |$)/ });
        await support.click();
        await expect(support).toHaveAttribute("aria-current", "page");
        await expect(page.getByRole("heading", { name: "Support desk", exact: true })).toBeVisible();
        await expect(page.getByRole("button", { name: "Create support ticket", exact: true })).toBeVisible();
        await expectAccessible(page, "Support", theme);
        snapshots.push([...shortcutFills, ...adminFills, ...helpSectionFills, ...helpFills]);
    }

    expect(snapshots[0]).not.toEqual(snapshots[1]);
});
