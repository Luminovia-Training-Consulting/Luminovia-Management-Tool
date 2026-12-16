import { expect, it } from "vitest";
import { administrationLinks } from "./navigation-links";

it("keeps scoped deletion and exposes schema reset only on compatible installations", () => {
  const links = administrationLinks(["admin"], ["users.manage"], true).map(
    ({ to }) => to,
  );
  expect(links).toContain("/admin/deletions");
  expect(links.includes("/admin/reset")).toBe(
    !import.meta.env.PORTAL_STORAGE_ONLY,
  );
  for (const roles of [["management"], ["lecturer"], ["client"]]) {
    expect(
      administrationLinks(roles, ["users.manage"], true).some(
        ({ to }) => to === "/admin/reset",
      ),
    ).toBe(false);
  }
  expect(administrationLinks(["admin"], ["users.manage"], false)).toEqual([]);
});
