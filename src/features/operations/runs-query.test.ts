import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { runsQuery } from "./data";

const fake = vi.hoisted(() => ({
  select: vi.fn(),
  order: vi.fn(),
  limit: vi.fn(),
  eq: vi.fn(),
  lte: vi.fn(),
  or: vi.fn(),
  range: vi.fn(),
  abortSignal: vi.fn(),
  rpc: vi.fn(),
}));

vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: fake.rpc,
    from: () => {
      const builder = {
        select: (...args: unknown[]) => {
          fake.select(...args);
          return builder;
        },
        order: (...args: unknown[]) => {
          fake.order(...args);
          return builder;
        },
        limit: (...args: unknown[]) => {
          fake.limit(...args);
          return builder;
        },
        eq: (...args: unknown[]) => {
          fake.eq(...args);
          return builder;
        },
        lte: (...args: unknown[]) => {
          fake.lte(...args);
          return builder;
        },
        or: (...args: unknown[]) => {
          fake.or(...args);
          return builder;
        },
        range: (...args: unknown[]) => {
          fake.range(...args);
          return builder;
        },
        abortSignal: (...args: unknown[]) => {
          fake.abortSignal(...args);
          return Promise.resolve({ data: [], error: null });
        },
      };
      return builder;
    },
  }),
}));

vi.mock("../../lib/native-read", () => ({
  nativeRead: vi.fn().mockResolvedValue(undefined),
}));

describe("runsQuery", () => {
  beforeEach(() => {
    vi.stubEnv("PORTAL_STORAGE_ONLY", "");
  });

  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it("selects both job_claims and own_claim embeds when withAssignments and withOwnClaim are both true", async () => {
    const actor = "11111111-1111-4111-8111-111111111111";
    const options = runsQuery(actor, true, false, true);
    const controller = new AbortController();

    const result = await options.queryFn!({
      queryKey: options.queryKey,
      signal: controller.signal,
      meta: undefined,
      client: undefined as never,
    });

    expect(result).toEqual([]);
    expect(fake.select).toHaveBeenCalledTimes(1);
    const selectClause = String(fake.select.mock.calls[0]?.[0] ?? "");
    expect(selectClause).toContain(
      "job_claims(status,lecturer_id,profiles!job_claims_lecturer_id_fkey(display_name))",
    );
    expect(selectClause).toContain("own_claim:job_claims(lecturer_id)");
    expect(fake.eq).toHaveBeenCalledWith("jobs.job_claims.status", "confirmed");
    expect(fake.eq).toHaveBeenCalledWith("jobs.own_claim.lecturer_id", actor);
    expect(fake.eq).toHaveBeenCalledWith("jobs.own_claim.status", "confirmed");
  });
});
