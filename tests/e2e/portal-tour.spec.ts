import { expect, test } from "@playwright/test";
import { actor, api, checked, login } from "./helpers/accounts-support";

test("old welcome bookmarks return to the dashboard without reopening the portal tour", async ({
  page,
}) => {
  const teacher = await actor("Fictional legacy welcome user", "lecturer");
  try {
    await page.addInitScript((id) => {
      sessionStorage.setItem(
        `luminovia.tour.v1.${id}`,
        JSON.stringify({ status: "active", step: "calendar" }),
      );
    }, teacher.id);
    await login(page, teacher.email);
    await page.goto("/welcome");
    await expect(page).toHaveURL((url) => url.pathname === "/");
    await expect(page.locator("main h1")).toBeVisible();
    await expect(page.locator(".portal-tour, .welcome-guide")).toHaveCount(0);
    await page.goto("/settings");
    await expect(
      page.getByRole("heading", { name: "Darstellung & Sprache" }),
    ).toBeVisible();
    await expect(page.getByText(/Portal-Rundgang|Portal-Umgang/)).toHaveCount(
      0,
    );
  } finally {
    const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
    await checked(service.auth.admin.deleteUser(teacher.id));
  }
});
