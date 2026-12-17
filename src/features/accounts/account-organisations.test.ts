// @vitest-environment node
/** Verify the account picker reaches active company rows beyond the REST response cap. */
import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { accountOrganisationsQuery } from "./api";

const fixture = vi.hoisted(() => ({
  rpc: vi.fn(),
  range: vi.fn(),
  order: vi.fn(),
  archiveFilter: vi.fn(),
}));

const companies = Array.from({ length: 1001 }, (_, index) => ({
  id: `company-${String(index).padStart(4, "0")}`,
  name: `Fictional company ${String(index).padStart(4, "0")}`,
}));

vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (route: string, args: { after?: string }) => {
      fixture.rpc(route, args);
      const start = args.after
        ? companies.findIndex((company) => company.id === args.after) + 1
        : 0;
      const result = Object.assign(
        Promise.resolve({
          data: companies.slice(start, start + 250),
          error: null,
        }),
        { abortSignal: () => result },
      );
      return result;
    },
    from: () => {
      const result = {
        select: () => result,
        is: (...args: unknown[]) => {
          fixture.archiveFilter(...args);
          return result;
        },
        order: (...args: unknown[]) => {
          fixture.order(...args);
          return result;
        },
        range: (from: number, to: number) => {
          fixture.range(from, to);
          return {
            abortSignal: async () => ({
              data: companies.slice(from, to + 1),
              error: null,
            }),
          };
        },
        then: (resolve: (page: unknown) => unknown) =>
          Promise.resolve({
            data: companies.slice(0, 1000),
            error: null,
          }).then(resolve),
      };
      return result;
    },
  }),
}));

const client = new QueryClient();
afterEach(() => client.clear());

it("reads every active organisation using a stable name and ID order", async () => {
  const result = await client.fetchQuery(accountOrganisationsQuery("actor-a"));
  expect(result).toEqual(companies);
  expect(fixture.rpc.mock.calls).toEqual([
    [
      "organisation_directory",
      { p_lookup: "companies", active: true, after: undefined },
    ],
    [
      "organisation_directory",
      { p_lookup: "companies", active: true, after: "company-0249" },
    ],
    [
      "organisation_directory",
      { p_lookup: "companies", active: true, after: "company-0499" },
    ],
    [
      "organisation_directory",
      { p_lookup: "companies", active: true, after: "company-0749" },
    ],
    [
      "organisation_directory",
      { p_lookup: "companies", active: true, after: "company-0999" },
    ],
  ]);
});
