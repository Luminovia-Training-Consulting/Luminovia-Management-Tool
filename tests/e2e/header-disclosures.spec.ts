/** Real keyboard and viewport checks for the authenticated mobile header. */
import { expect, test, type Locator } from "@playwright/test";
import { actor, api, checked, login } from "./helpers/accounts-support";

async function expectInsideViewport(panel: Locator) {
  await expect(panel).toBeVisible();
  const position = await panel.evaluate((element) => {
    const bounds = element.getBoundingClientRect();
    return {
      left: bounds.left,
      right: window.innerWidth - bounds.right,
      top: bounds.top,
      bottom: window.innerHeight - bounds.bottom,
    };
  });
  for (const [edge, distance] of Object.entries(position))
    expect(distance, `${edge} edge stays in view`).toBeGreaterThanOrEqual(-1);
}

test("mobile header panels fit a wrapped toolbar and return keyboard focus", async ({
  page,
}) => {
  const admin = await actor("Fictional mobile administrator", "admin");
  try {
    await page.setViewportSize({ width: 320, height: 600 });
    await login(page, admin.email);
    const skipLink = page.locator(".skip-link");
    await expect(skipLink).toHaveCSS("clip-path", "inset(50%)");
    await page.keyboard.press("Tab");
    await expect(skipLink).toBeFocused();
    await expect(skipLink).toHaveCSS("clip-path", "none");
    await page.keyboard.press("Enter");
    await expect(page.locator("main#main")).toBeFocused();
    const header = page.locator(".topbar");
    const account = header.locator(".account-menu");
    const language = account.getByRole("combobox", {
      name: /^(Sprache|Language)$/,
    });
    const theme = account.getByRole("combobox", {
      name: /^(Farbschema|Theme)$/,
    });
    const more = header.locator(".mobile-more");
    const bell = header.locator(".notification-menu");

    for (const [locale, appearance] of [
      ["de", "light"],
      ["en", "dark"],
    ]) {
      await expect(language).toBeHidden();
      await expect(theme).toBeHidden();
      const accountTrigger = account.locator("summary");
      await accountTrigger.click();
      await language.selectOption(locale);
      await theme.selectOption(appearance);
      await expect(page.locator("html")).toHaveAttribute("lang", locale);
      await expect(page.locator("html")).toHaveAttribute(
        "data-theme",
        appearance,
      );

      await expectInsideViewport(account.locator(".account-menu-panel"));
      const signout = { name: /^(Abmelden|Sign out)$/ };
      await expect(account.getByRole("button", signout)).toHaveCount(0);
      await expect(header.getByRole("button", signout)).toHaveCount(0);
      await account.getByRole("link").first().focus();
      await page.keyboard.press("Escape");
      await expect(accountTrigger).toBeFocused();
      await expect(account).toHaveJSProperty("open", false);

      await expect(
        header.getByRole("combobox", {
          name: /^(Navigationsvorschau|Navigation preview)$/,
        }),
      ).toHaveCount(0);

      await bell.locator("summary").click();
      await expectInsideViewport(bell.locator(".notification-popover"));
      await more.locator("summary").click();
      await expect(bell).toHaveJSProperty("open", false);
      const menuPanel = more.locator(".mobile-menu-panel");
      await expectInsideViewport(menuPanel);
      await expect(menuPanel).toHaveCSS("position", "fixed");
      await expect(more.locator("nav")).toHaveCSS("overflow-y", "auto");
      const footer = menuPanel.locator(".mobile-menu-footer");
      await expect(footer).toBeVisible();
      await expect(footer.getByRole("button", signout)).toBeVisible();
      await expect(page.getByRole("button", signout)).toHaveCount(1);
      const bottomGap = await menuPanel.evaluate((panel) => {
        const panelBottom = panel.getBoundingClientRect().bottom;
        const footerBottom = panel
          .querySelector(".mobile-menu-footer")!
          .getBoundingClientRect().bottom;
        return panelBottom - footerBottom;
      });
      expect(bottomGap).toBeLessThanOrEqual(1);
      await expect(header.getByRole("search")).toHaveCount(1);
      await expect(header.locator(".notification-menu")).toHaveCount(1);
      await page.keyboard.press("Escape");
      await expect(more).toHaveJSProperty("open", false);
      await expect(more.locator("summary")).toBeFocused();

      // Tab follows the toolbar row into the full-width search row.
      const search = header.getByRole("search");
      const input = search.getByRole("searchbox");
      const home = header.getByRole("link", {
        name: /^(Zur Übersicht|Go to dashboard)$/,
      });
      const searchBounds = await search.boundingBox();
      const homeBounds = await home.boundingBox();
      expect(searchBounds!.y).toBeGreaterThanOrEqual(
        homeBounds!.y + homeBounds!.height,
      );
      await home.focus();
      for (const control of [
        bell.locator("summary"),
        accountTrigger,
        more.locator("summary"),
        input,
        search.getByRole("button"),
      ]) {
        await page.keyboard.press("Tab");
        await expect(control).toBeFocused();
      }
    }

    // A rotating device can cross both sides of the toolbar breakpoint. Keep
    // the same focused input and draft query while rearranging its siblings.
    const searchInput = header.getByRole("searchbox");
    await searchInput.fill("Fictional search");
    await page.setViewportSize({ width: 800, height: 600 });
    await expect(
      header.locator(".header-global-search + .topbar-actions"),
    ).toBeVisible();
    await expect(searchInput).toBeFocused();
    await expect(searchInput).toHaveValue("Fictional search");
    await page.setViewportSize({ width: 320, height: 600 });
    await expect(
      header.locator(".topbar-actions + .header-global-search"),
    ).toBeVisible();
    await expect(searchInput).toBeFocused();
    await expect(searchInput).toHaveValue("Fictional search");

    await page.setViewportSize({ width: 320, height: 240 });
    await more.locator("summary").click();
    await expectInsideViewport(more.locator(".mobile-menu-panel"));
    await expect(more.locator(".mobile-menu-footer")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(more.locator("summary")).toBeFocused();

    await page.goto("/admin/people");
    const peopleSearch = page.locator("#people-search");
    await expect(peopleSearch).toBeVisible();
    const widths = await peopleSearch.evaluate((element) => ({
      field: element.getBoundingClientRect().right,
      page: document.documentElement.scrollWidth,
    }));
    expect(widths.field).toBeLessThanOrEqual(320);
    expect(widths.page).toBeLessThanOrEqual(320);
    await more.locator("summary").click();
    await more.getByRole("button", { name: /Abmelden|Sign out/ }).click();
    await expect(page).toHaveURL(/\/login$/);
  } finally {
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    await checked(service.auth.admin.deleteUser(admin.id));
  }
});
