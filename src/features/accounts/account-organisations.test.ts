// @vitest-environment node
/** Verify the account picker reaches active company rows beyond the REST response cap. */
import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { accountOrganisationsQuery } from "./api";

const fixture = vi.hoisted(() => ({
  range: vi.fn(),
  order: vi.fn(),
  archiveFilter: vi.fn(),
}));

const companies = Array.from({ length: 1001 }, (_, index) => ({
  id: `company-${index}`,
  name: `Fictional company ${String(index).padStart(4, "0")}`,
}));

vi.mock("../../lib/supabase", () => ({
  db: () => ({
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
  expect(fixture.range.mock.calls).toEqual([
    [0, 249],
    [250, 499],
    [500, 749],
    [750, 999],
    [1000, 1249],
  ]);
  expect(fixture.order.mock.calls.slice(0, 2)).toEqual([["name"], ["id"]]);
  expect(fixture.archiveFilter).toHaveBeenCalledWith("archived_at", null);
});
