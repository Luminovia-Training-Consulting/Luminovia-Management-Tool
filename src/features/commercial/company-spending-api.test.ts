// @vitest-environment node
/** Keep every browser page inside the same native company-local reporting window. */
import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import {
  companyMonthlySpendingQuery,
  commissionKeys,
  type CompanyMonthlySpending,
} from "./commission-api";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

afterEach(() => {
  vi.useRealTimers();
  rpc.mockReset();
});

it("pins the native reporting instant across pages, even when the browser clock advances", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  const at = "2027-01-31T12:15:00.000Z";
  vi.setSystemTime(new Date(at));
  const dataset: CompanyMonthlySpending[] = Array.from(
    { length: 251 },
    (_, index) => ({
      organisation_id: `company-${index}`,
      organisation_name: `Fictional company ${index}`,
      time_zone: "Pacific/Kiritimati",
      currency: "EUR",
      month_start: "2027-02-01",
      gross_amount: index + 1,
      claim_count: 1,
    }),
  );
  const ranges = vi.fn();
  const orders = vi.fn();
  const aborts = vi.fn();
  rpc.mockImplementation(() => {
    let rows = dataset;
    const request = {
      order(column: string) {
        orders(column);
        return request;
      },
      range(from: number, to: number) {
        ranges(from, to);
        rows = dataset.slice(from, to + 1);
        return request;
      },
      async abortSignal(signal: AbortSignal) {
        aborts(signal);
        vi.setSystemTime(new Date("2027-02-01T12:15:00Z"));
        return { data: rows, error: null };
      },
    };
    return request;
  });
  const query = companyMonthlySpendingQuery("actor", null);
  expect(query.queryKey).toEqual(commissionKeys.monthlySpending("actor", null));
  expect(await new QueryClient().fetchQuery(query)).toEqual(dataset);
  expect(rpc.mock.calls).toEqual(
    Array.from({ length: 2 }, () => [
      "company_monthly_spending_window",
      { p_organisation_id: null, p_as_of: at },
    ]),
  );
  expect(ranges.mock.calls).toEqual([
    [0, 249],
    [250, 499],
  ]);
  expect(orders.mock.calls.slice(0, 4)).toEqual([
    ["organisation_name"],
    ["organisation_id"],
    ["currency"],
    ["month_start"],
  ]);
  expect(aborts.mock.calls).toEqual([
    [expect.any(AbortSignal)],
    [expect.any(AbortSignal)],
  ]);
});
