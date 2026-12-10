/** Verify the administrator role editor in an isolated portal. */
import { expect, test } from "@playwright/test";
import { actor, api, checked, login } from "./helpers/accounts-support";

test.skip(
  process.env.PORTAL_TEST_MODE !== "1",
  "Administrator account fixtures require the isolated portal test stack.",
);

test("administrators can edit peer roles while self access uses its own controls", async ({
  page,
}) => {
  test.setTimeout(90_000);
  const service = api(process.env.SUPABASE_SERVICE_ROLE_KEY!);
  const users: Awaited<ReturnType<typeof actor>>[] = [];
  try {
    const admin = await actor("Fictional administrator", "admin");
    users.push(admin);
    const peer = await actor("Fictional peer administrator", "admin");
    users.push(peer);

    await login(page, admin.email);
    await page.goto("/admin/accounts");
    await expect(
      page.getByRole("heading", { name: "Konten & Zugänge", exact: true }),
    ).toBeVisible();
    const search = page.getByRole("searchbox", {
      name: "Konten suchen",
      exact: true,
    });
    const accountRow = (email: string) =>
      page
        .locator(".account-list")
        .getByRole("listitem")
        .filter({
          has: page.getByText(email, { exact: true }),
        });
    const rolesButton = { name: "Rollen bearbeiten", exact: true };

    await search.fill(admin.email);
    const ownRow = accountRow(admin.email);
    await expect(
      ownRow.getByText("Administration", { exact: true }),
    ).toBeVisible();
    await expect(ownRow.getByRole("button", rolesButton)).toHaveCount(0);
    await expect(
      ownRow.getByRole("button", { name: "Meine Rollen", exact: true }),
    ).toBeVisible();

    await search.fill(peer.email);
    const peerRow = accountRow(peer.email);
    await expect(
      peerRow.getByText("Administration", { exact: true }),
    ).toBeVisible();
    await peerRow.getByRole("button", rolesButton).click();
    const roles = page.getByRole("dialog", rolesButton);
    await expect(
      roles.getByRole("checkbox", { name: "Administration", exact: true }),
    ).toBeChecked();
    const managementRole = roles.getByRole("checkbox", {
      name: "Plattformmanagement",
      exact: true,
    });
    await expect(managementRole).toBeEnabled();
    await expect(
      roles.getByRole("checkbox", {
        name: "Plattformleitung",
        exact: true,
      }),
    ).toHaveCount(0);
    await managementRole.check();
    const save = { name: "Rollen speichern", exact: true };
    await roles.getByRole("button", save).click();
    const confirmation = page.getByRole("dialog", {
      name: `Rollen für ${peer.name} ändern?`,
      exact: true,
    });
    await confirmation.getByRole("button", save).click();
    await expect(confirmation).toBeHidden();
    await expect(
      peerRow.getByText("Administration · Plattformmanagement", {
        exact: true,
      }),
    ).toBeVisible();
  } finally {
    for (const user of users.reverse()) {
      await checked(service.auth.admin.deleteUser(user.id));
    }
  }
});
