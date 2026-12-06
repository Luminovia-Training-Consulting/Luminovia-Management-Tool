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
  await trigger.click();
  await menu.getByRole("combobox", { name }).selectOption(value);
  await trigger.press("Escape");
  await expect(menu).toHaveJSProperty("open", false);
}
