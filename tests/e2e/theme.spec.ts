/** Verify the actual light and dark palettes on the main surfaces in both browser layouts. */
import { selectPortalPreference } from "./helpers/preferences";
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { actor, adminLogin } from "./helpers/accounts-support";

/** Check that section identity comes from the top border and the fills stay neutral. */
async function navigationStripes(cards: Locator, minimum: number) {
    await expect(cards.nth(minimum - 1)).toBeVisible();
    const styles = await cards.evaluateAll((elements) => {
        const probe = document.createElement("span");
        probe.hidden = true;
        document.body.append(probe);
        try {
            const neutralFills = [
                "var(--surface)",
                "color-mix(in srgb, var(--ink) 5%, var(--surface))",
                "color-mix(in srgb, var(--ink) 8%, var(--surface))",
            ].map((background) => {
                probe.style.background = background;
                return getComputedStyle(probe).backgroundColor;
            });
            return elements.map((element) => {
                const style = getComputedStyle(element);
                return {
                    neutral: neutralFills.includes(style.backgroundColor),
                    stripe: style.borderTopColor,
                    width: style.borderTopWidth,
                    sideWidth: style.borderInlineStartWidth,
                };
            });
        } finally {
            probe.remove();
        }
    });
    for (const style of styles) {
        expect(style.neutral).toBe(true);
        expect(style.width).toBe("2px");
        expect(style.sideWidth).toBe("1px");
    }
    const stripes = styles.map(({ stripe }) => stripe);
    expect(new Set(stripes).size).toBeGreaterThanOrEqual(minimum);
    return stripes;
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
    test.setTimeout(120_000);
    await page.emulateMedia({ reducedMotion: "reduce" });
    const administrator = await actor("Fictional theme administrator", "admin");
    await adminLogin(page, administrator);
    await selectPortalPreference(page, "language", "en");
    const snapshots: string[][] = [];

    for (const theme of ["light", "dark"]) {
        await page.goto("/");
        await selectPortalPreference(page, "theme", theme);
        await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
        const shortcuts = page.getByRole("navigation", { name: "Quick links", exact: true });
        await expect(shortcuts.getByRole("link")).toHaveCount(4);
        const shortcutStripes = await navigationStripes(shortcuts.getByRole("link"), 4);
        await expectAccessible(page, "Dashboard", theme);
        await page.screenshot({ path: `.local/screenshots/${testInfo.project.name}-theme-dashboard-${theme}.png` });

        await page.goto("/admin");
        const admin = page.getByRole("navigation", { name: "Administration", exact: true });
        await expect(admin.getByRole("link")).toHaveCount(5);
        const adminOverviewStripes = await navigationStripes(admin.getByRole("link"), 5);
        for (const href of ["/admin/operations", "/admin/directory", "/admin/finance", "/admin/files", "/admin/platform"]) {
            await expect(page.locator(`main a[href="${href}"]`)).toHaveCount(1);
        }
        await expectAccessible(page, "Administration", theme);
        await page.screenshot({ path: `.local/screenshots/${testInfo.project.name}-theme-administration-${theme}.png` });
        await admin.getByRole("link", { name: /^Course operations/ }).click();
        const adminStripes = await navigationStripes(admin.getByRole("link"), 6);
        const destinations = page.getByRole("navigation", { name: "Course operations", exact: true });
        await expect(destinations.getByRole("link").first()).toBeVisible();
        await expect(destinations.locator("a[data-tone]")).toHaveCount(0);
        await expect(admin.getByRole("link", { name: /^Course operations/ })).toHaveAttribute("aria-current", "page");
        await admin.getByRole("link", { name: /^Overview(?: |$)/ }).click();
        await expect(page).toHaveURL(/\/admin$/);

        await page.goto("/courses");
        const courses = page.getByRole("navigation", { name: "Course sections", exact: true });
        await expect(courses.getByRole("button", { name: /^Readiness/ })).toBeVisible();
        const courseStripes = await navigationStripes(courses.locator("a, button"), 2);
        await expect(courses.getByRole("button", { name: /^Courses/ })).toHaveAttribute("aria-current", "page");

        await page.goto("/lms");
        const lms = page.getByRole("navigation", { name: "LMS sections", exact: true });
        let lmsStripes: string[];
        if (testInfo.project.use.isMobile) {
            const picker = lms.getByRole("combobox", { name: "LMS section", exact: true });
            const open = lms.getByRole("button", { name: "Open LMS section", exact: true });
            await expect(picker).toHaveValue("courses");
            await expect(open).toBeDisabled();
            await expect(picker.getByRole("option", { name: "Exams", exact: true })).toHaveCount(0);
            lmsStripes = [];
            for (const [view, name] of [
                ["classes", "Classes"],
                ["participants", "Participants"],
                ["programmes", "Learning programmes"],
                ["courses", "Courses"],
            ]) {
                await picker.selectOption({ value: view, label: name });
                await open.click();
                await expect(page).toHaveURL(view === "courses" ? "/lms" : `/lms?view=${view}`);
                await expect(page.getByRole("group", { name, exact: true })).toBeFocused();
                await expect(open).toBeDisabled();
                lmsStripes.push(...await navigationStripes(lms.locator("form"), 1));
            }
            expect(new Set(lmsStripes).size).toBe(4);
        } else {
            await expect(lms.getByRole("link", { name: "Classes", exact: true })).toBeVisible();
            await expect(lms.getByRole("link", { name: "Exams", exact: true })).toHaveCount(0);
            lmsStripes = await navigationStripes(lms.getByRole("link"), 4);
            await expect(lms.getByRole("link", { name: "Courses", exact: true })).toHaveAttribute("aria-current", "page");
        }
        await expectAccessible(page, "LMS", theme);

        await page.goto("/assistance");
        const helpSections = page.getByRole("navigation", { name: "Help & support", exact: true });
        await expect(helpSections.getByRole("link")).toHaveCount(3);
        await expect(page.getByRole("link", { name: /Swagger UI|OpenAPI JSON/ })).toHaveCount(0);
        await page.getByRole("button", { name: "Solve problems", exact: true }).click();
        await expect(page.getByRole("heading", { name: "Solve problems step by step" })).toBeFocused();
        await expectAccessible(page, "Help and troubleshooting", theme);
        await page.screenshot({ path: `.local/screenshots/${testInfo.project.name}-theme-help-${theme}.png` });

        await helpSections.getByRole("link", { name: "API & integrations" }).click();
        const api = page.getByRole("navigation", { name: "API & integrations", exact: true });
        const apiStripes = await navigationStripes(api.getByRole("link"), 3);
        const support = helpSections.getByRole("link", { name: "My tickets" });
        await support.click();
        await expect(support).toHaveAttribute("aria-current", "page");
        await expect(page.getByRole("heading", { name: "My tickets", exact: true })).toBeVisible();
        await expect(page.getByRole("button", { name: "Create support ticket", exact: true })).toBeVisible();
        await expectAccessible(page, "Support", theme);
        snapshots.push([...shortcutStripes, ...adminOverviewStripes, ...adminStripes, ...courseStripes, ...lmsStripes, ...apiStripes]);
    }

    expect(snapshots[0]).not.toEqual(snapshots[1]);
});
