import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { QueryClient } from "@tanstack/react-query";
import { calendarCourseRunsQuery } from "../operations/data";
import {
  calendarAssignmentsQuery,
  calendarAssignmentStartQuery,
} from "./calendar-window-api";
import { calendarCourseRunsPageSchema } from "./course-window-schema";

const mockFrom = vi.fn();
const mockRpc = vi.fn();

vi.mock("../../lib/supabase", () => ({
  db: () => ({
    from: (...args: unknown[]) => mockFrom(...args),
    rpc: (...args: unknown[]) => mockRpc(...args),
  }),
}));

function makeDirectoryQuery(rows: unknown[]) {
  const eqCalls: Array<[string, unknown]> = [];
  const builder = {
    select: vi.fn().mockReturnThis(),
    eq: vi.fn((col: string, val: unknown) => {
      eqCalls.push([col, val]);
      return builder;
    }),
    is: vi.fn().mockReturnThis(),
    lt: vi.fn().mockReturnThis(),
    gt: vi.fn().mockReturnThis(),
    order: vi.fn().mockReturnThis(),
    range: vi.fn().mockReturnThis(),
    limit: vi.fn().mockReturnThis(),
    abortSignal: vi.fn().mockImplementation(() => ({
      then: (resolve: (value: unknown) => unknown) =>
        Promise.resolve({ data: rows, error: null }).then(resolve),
      maybeSingle: () =>
        Promise.resolve({ data: rows[0] ?? null, error: null }),
    })),
  };
  return { builder, eqCalls };
}

describe("calendar-window-api and course-window-schema", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.stubEnv("PORTAL_STORAGE_ONLY", "");
  });

  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it("keeps personal conflict checks separate from the shared calendar cache", () => {
    const window = { from: "2030-01-01", to: "2030-02-01" };
    expect(calendarAssignmentsQuery("actor", window).queryKey).not.toEqual(
      calendarAssignmentsQuery("actor", window, false).queryKey,
    );
  });

  it("omits lecturer_id filters in PGRST202 fallback when ownOnly is false, while preserving them when ownOnly is true", async () => {
    const actor = "11111111-1111-4111-8111-111111111111";
    const jobId = "22222222-2222-4222-8222-222222222222";
    const sessionRow = {
      id: "33333333-3333-4333-8333-333333333333",
      starts_at: "2030-01-01T08:00:00Z",
      ends_at: "2030-01-01T10:00:00Z",
      job_claims: { job_id: jobId },
    };

    mockRpc.mockReturnValue({
      abortSignal: async () => ({
        data: null,
        error: {
          code: "PGRST202",
          message:
            "Could not find the function public.personal_calendar_window",
        },
      }),
    });

    const calendarFallback = makeDirectoryQuery([sessionRow]);
    mockFrom.mockReturnValueOnce(calendarFallback.builder);
    const sharedRows = await calendarAssignmentsQuery(
      actor,
      { from: "2030-01-01T00:00:00Z", to: "2030-02-01T00:00:00Z" },
      false,
    ).queryFn!({
      signal: new AbortController().signal,
      queryKey: ["claims", actor, "calendar", "", "", "visible"],
      meta: undefined,
      client: {} as never,
    });
    expect(sharedRows).toEqual([sessionRow]);
    expect(calendarFallback.eqCalls).toEqual([
      ["job_claims.status", "confirmed"],
    ]);

    const ownFallback = makeDirectoryQuery([sessionRow]);
    mockFrom.mockReturnValueOnce(ownFallback.builder);
    await calendarAssignmentsQuery(actor, {
      from: "2030-01-01T00:00:00Z",
      to: "2030-02-01T00:00:00Z",
    }).queryFn!({
      signal: new AbortController().signal,
      queryKey: ["claims", actor, "calendar", "", "", "own"],
      meta: undefined,
      client: {} as never,
    });
    expect(ownFallback.eqCalls).toEqual([
      ["job_claims.status", "confirmed"],
      ["lecturer_id", actor],
      ["job_claims.lecturer_id", actor],
    ]);
  });

  it("omits lecturer_id filters in calendarAssignmentStartQuery PGRST202 fallback", async () => {
    const actor = "11111111-1111-4111-8111-111111111111";
    const jobId = "22222222-2222-4222-8222-222222222222";
    mockRpc.mockReturnValue({
      abortSignal: async () => ({
        data: null,
        error: {
          code: "PGRST202",
          message:
            "Could not find the function public.calendar_assignment_start",
        },
      }),
    });

    const startFallback = makeDirectoryQuery([
      { starts_at: "2030-05-01T09:00:00Z" },
    ]);
    mockFrom.mockReturnValueOnce(startFallback.builder);
    const start = await calendarAssignmentStartQuery(actor, jobId).queryFn!({
      signal: new AbortController().signal,
      queryKey: ["claims", actor, "calendar-start", jobId],
      meta: undefined,
      client: {} as never,
    });
    expect(start).toBe("2030-05-01T09:00:00Z");
    expect(startFallback.eqCalls).toEqual([
      ["job_claims.status", "confirmed"],
      ["job_claims.job_id", jobId],
    ]);
  });

  it("stops a repeated course cursor rather than reading the same window forever", async () => {
    const client = new QueryClient();
    const page = {
      abortSignal: async () => ({
        data: { items: [], next_after: "11111111-1111-4111-8111-111111111111" },
        error: null,
      }),
    };
    mockRpc
      .mockReturnValueOnce(page)
      .mockReturnValueOnce(page)
      .mockReturnValueOnce(undefined);
    await expect(
      client.fetchQuery(
        calendarCourseRunsQuery("actor", "2030-01-01", "2030-02-01"),
      ),
    ).rejects.toThrow("calendar_course_cursor_repeated");
    expect(mockRpc).toHaveBeenCalledTimes(2);
    client.clear();
  });

  it("parses course runs with time_zone and lecturers strictly", () => {
    const valid = calendarCourseRunsPageSchema.parse({
      items: [
        {
          id: "11111111-1111-4111-8111-111111111111",
          template_id: "22222222-2222-4222-8222-222222222222",
          organisation_id: "33333333-3333-4333-8333-333333333333",
          time_zone: "America/New_York",
          lecturers: [
            {
              id: "44444444-4444-4444-8444-444444444444",
              display_name: "Dr. Ada Lovelace",
            },
          ],
          course_templates: {
            title: "Company Course",
            course_template_topics: [],
          },
          organisations: { name: "Acme" },
          course_sessions: [
            {
              id: "55555555-5555-4555-8555-555555555555",
              starts_at: "2030-01-01T13:00:00Z",
              ends_at: "2030-01-01T15:00:00Z",
            },
          ],
        },
      ],
      next_after: null,
    });
    expect(valid.items[0].time_zone).toBe("America/New_York");
    expect(valid.items[0].lecturers).toEqual([
      {
        id: "44444444-4444-4444-8444-444444444444",
        display_name: "Dr. Ada Lovelace",
      },
    ]);
    expect(() =>
      calendarCourseRunsPageSchema.parse({
        items: [{ ...valid.items[0], time_zone: "Invalid/Zone" }],
        next_after: null,
      }),
    ).toThrow();
  });
});
