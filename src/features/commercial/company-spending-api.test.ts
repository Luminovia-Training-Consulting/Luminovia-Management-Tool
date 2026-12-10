import { QueryClient } from "@tanstack/react-query";
import { expect, it, vi } from "vitest";
import { companyMonthlySpendingQuery, commissionKeys } from "./commission-api";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

it("requests only the company-scoped gross projection with an actor-bound cache key", async () => {
  const abortSignal = vi.fn().mockResolvedValueOnce({
    data: [{ organisation_id: "own", gross_amount: 100 }],
    error: null,
  });
  rpc.mockReturnValueOnce({ abortSignal });
  const query = companyMonthlySpendingQuery("actor", "own");
  expect(query.queryKey).toEqual(
    commissionKeys.monthlySpending("actor", "own"),
  );
  expect(await new QueryClient().fetchQuery(query)).toEqual([
    { organisation_id: "own", gross_amount: 100 },
  ]);
  expect(rpc).toHaveBeenCalledWith("company_monthly_accepted_spending", {
    p_organisation_id: "own",
  });
  expect(abortSignal).toHaveBeenCalledWith(expect.any(AbortSignal));
});
