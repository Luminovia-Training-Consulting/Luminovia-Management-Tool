import { expect, type Page } from "@playwright/test";

const preferenceNames = {
  language: /^(Sprache|Language)$/,
  theme: /^(Farbschema|Theme)$/,
};

/** Use the current settings page or the account menu without leaving the workflow under test. */
export async function selectPortalPreference(
  page: Page,
  preference: keyof typeof preferenceNames,
  value: string,
) {
  const name = preferenceNames[preference];
  const setting = page.getByRole("combobox", { name });
  const menu = page.locator(".topbar .account-menu");
  const trigger = menu.locator(":scope > summary");
  await expect(setting.or(trigger).first()).toBeVisible();
  if (await setting.isVisible()) {
    await setting.selectOption(value);
    return;
  }
  const combo = menu.getByRole("combobox", { name });
  await expect(async () => {
    if (!(await menu.evaluate((el) => (el as HTMLDetailsElement).open))) {
      await trigger.click({ timeout: 2500 });
    }
    await combo.selectOption(value, { timeout: 2500 });
  }).toPass({ timeout: 15_000 });
  if (await menu.evaluate((el) => (el as HTMLDetailsElement).open)) {
    await trigger.press("Escape");
  }
  await expect(menu).toHaveJSProperty("open", false);
}
