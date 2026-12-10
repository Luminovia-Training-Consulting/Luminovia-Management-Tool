/**
 * Regressions for cent-exact shares, capacity offers and unchanged historical gross values. Pure
 * projection tests do not replace native commercial permission checks.
 */
import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import {
  companyMonthlySpendingQuery,
  commissionReportJobQuery,
  commissionReportQuery,
  type CommissionRecord,
  revenueTotals,
  splitFee,
} from "./commission-api";
import { parseInvoiceLabels } from "./api";

const { rpc } = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

/** Create a fictional commission record with explicit overrides for boundary cases. */
function record(overrides: Partial<CommissionRecord> = {}): CommissionRecord {
  return {
    job_id: crypto.randomUUID(),
    claim_id: "claim",
    organisation_id: "org",
    organisation_name: "Fictional academy",
    title: "QA",
    status: "filled",
    pricing_model: "commission",
    currency: "EUR",
    gross_amount: 100,
    gross_total_amount: 403.01,
    platform_percent: 50,
    platform_total_amount: 201.51,
    lecturer_net_amount: 50,
    lecturer_net_total_amount: 201.5,
    lecturer_id: "lecturer",
    lecturer_name: "QA lecturer",
    accepted_at: "2030-01-01T00:00:00Z",
    ...overrides,
  };
}

describe("commission previews and truthful original-currency reporting", () => {
  it("counts a three-position quote once while summing only actual accepted positions", () => {
    const first = record({
      job_id: "shared-course",
      claim_id: "first",
      capacity: 3,
    });
    const second = record({
      job_id: "shared-course",
      claim_id: "second",
      capacity: 3,
    });
    const totals = revenueTotals([first, second])[0];
    expect(totals.offered).toBe(1209.03);
    expect(totals.accepted).toBe(806.02);
    expect(totals.lecturer).toBe(403);
    expect(totals.platform).toBe(403.02);
    expect(totals.count).toBe(2);
  });
  it("rounds the lecturer share first as PostgreSQL does", () => {
    expect(splitFee(403.01, 50)).toEqual({
      gross: 403.01,
      lecturer: 201.51,
      platform: 201.5,
    });
    expect(splitFee(100, 30)).toEqual({
      gross: 100,
      lecturer: 30,
      platform: 70,
    });
    expect(splitFee(17.13, 0)).toEqual({
      gross: 17.13,
      lecturer: 0,
      platform: 17.13,
    });
    expect(splitFee(17.13, 100)).toEqual({
      gross: 17.13,
      lecturer: 17.13,
      platform: 0,
    });
  });
  it("rejects invalid prices instead of displaying invented financial values", () => {
    for (const [gross, percent] of [
      [-1, 50],
      [Infinity, 50],
      [100, NaN],
      [100, 100.001],
      [100, -0.001],
    ])
      expect(() => splitFee(gross, percent)).toThrow();
  });
  it("keeps unclaimed offers apart from accepted revenue and never invents legacy gross", () => {
    const rows = [
      record(),
      record({
        currency: "AUD",
        gross_total_amount: 1000,
        platform_total_amount: 250,
        lecturer_net_total_amount: 750,
      }),
      record({
        claim_id: null,
        gross_total_amount: 100,
        lecturer_net_total_amount: 50,
      }),
      record({
        pricing_model: "legacy_net",
        gross_amount: null,
        gross_total_amount: null,
        platform_percent: null,
        platform_total_amount: null,
        lecturer_net_total_amount: 300,
      }),
    ];
    expect(revenueTotals(rows)).toEqual([
      {
        currency: "EUR",
        offered: 503.01,
        accepted: 403.01,
        lecturer: 501.5,
        platform: 201.51,
        count: 2,
        unknown: 1,
      },
      {
        currency: "AUD",
        offered: 1000,
        accepted: 1000,
        lecturer: 750,
        platform: 250,
        count: 1,
        unknown: 0,
      },
    ]);
  });
  it("normalizes invoice metadata labels without letting them alter price snapshots", () => {
    expect(parseInvoiceLabels(" Reviewed , EUR, Reviewed, ")).toEqual([
      "Reviewed",
      "EUR",
    ]);
    expect(() => parseInvoiceLabels("a".repeat(51))).toThrow();
    expect(() =>
      parseInvoiceLabels(
        Array.from({ length: 11 }, (_, i) => `label${i}`).join(","),
      ),
    ).toThrow();
    expect(() => parseInvoiceLabels("unsafe\nlabel")).toThrow();
  });
});

describe("commission report request scope", () => {
  it("passes cancellation of an obsolete company spending query to the RPC", async () => {
    const abortSignal = vi.fn(
      (signal: AbortSignal) =>
        new Promise((resolve) => {
          signal.addEventListener(
            "abort",
            () => resolve({ data: [], error: null }),
            { once: true },
          );
        }),
    );
    const request = { order: () => request, range: () => request, abortSignal };
    rpc.mockReset().mockReturnValue(request);
    const client = new QueryClient();
    const query = companyMonthlySpendingQuery("client", "fictional-company");
    const cancelled = expect(client.fetchQuery(query)).rejects.toBeDefined();

    expect(rpc).toHaveBeenCalledWith("company_monthly_spending_window", {
      p_organisation_id: "fictional-company",
      p_as_of: expect.stringMatching(/^\d{4}-\d{2}-\d{2}T/),
    });
    expect(abortSignal).toHaveBeenCalledTimes(1);
    const [[signal]] = abortSignal.mock.calls;
    expect(signal.aborted).toBe(false);
    await client.cancelQueries({ queryKey: query.queryKey });
    expect(signal.aborted).toBe(true);
    await cancelled;
    client.clear();
  });

  it("totals authorized pages beyond the REST cap in an explicit stable order", async () => {
    const records = Array.from({ length: 1002 }, (_, index) =>
      record({
        job_id: `fictional-job-${index}`,
        gross_total_amount: 10,
        platform_total_amount: 5,
        lecturer_net_total_amount: 5,
      }),
    );
    const read = vi.fn((from: number, to: number) => ({
      abortSignal: async () => ({
        data: records.slice(from, to + 1),
        error: null,
      }),
    }));
    const claimOrder = vi.fn(() => ({ range: read }));
    const jobOrder = vi.fn(() => ({ order: claimOrder }));
    rpc.mockReset().mockReturnValue({ order: jobOrder });

    const rows = await new QueryClient().fetchQuery(
      commissionReportQuery("finance", "fictional-company"),
    );

    expect(rpc).toHaveBeenNthCalledWith(1, "commission_report", {
      p_organisation_id: "fictional-company",
    });
    expect(jobOrder).toHaveBeenCalledWith("job_id");
    expect(claimOrder).toHaveBeenCalledWith("claim_id");
    expect(read.mock.calls).toEqual([
      [0, 249],
      [250, 499],
      [500, 749],
      [750, 999],
      [1000, 1249],
    ]);
    expect(rows).toEqual(records);
    expect(revenueTotals(rows)[0]).toMatchObject({
      accepted: 10020,
      platform: 5010,
      count: 1002,
    });
  });

  it("calculates the price split for only the requested job in PostgreSQL", async () => {
    const selected = record({ job_id: "older-job" });
    const abortSignal = vi
      .fn()
      .mockResolvedValue({ data: [selected], error: null });
    const order = vi.fn(() => ({ abortSignal }));
    rpc.mockReset().mockReturnValue({ order });

    const client = new QueryClient();
    const query = commissionReportJobQuery("finance", selected.job_id);
    expect(await client.fetchQuery(query)).toEqual([selected]);

    expect(rpc).toHaveBeenCalledExactlyOnceWith("job_commission_report", {
      p_job_id: selected.job_id,
    });
    expect(order).toHaveBeenCalledExactlyOnceWith("claim_id");
    expect(abortSignal).toHaveBeenCalledExactlyOnceWith(
      expect.any(AbortSignal),
    );
    expect(query.queryKey).not.toEqual(
      commissionReportQuery("finance").queryKey,
    );
  });
});
