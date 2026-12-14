/** Read source records for the request desk under the existing assignment and withdrawal access rules. */
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { throwPagedReadError } from "../../lib/paged-read";
import { nativeRead } from "../../lib/native-read";
import { db } from "../../lib/supabase";

const uuid = z.uuid();
const instant = z.iso.datetime({ offset: true });
const withdrawalItem = z.object({
  id: uuid,
  claim_id: uuid,
  job_id: uuid,
  job_title: z.string(),
  lecturer_name: z.string(),
  status: z.enum([
    "pending",
    "approved",
    "rejected",
    "withdrawn",
    "superseded",
  ]),
  created_at: instant,
  resolved_at: instant.nullable(),
  can_review: z.boolean(),
});
const withdrawalCaseCursor = z.object({ at: instant, id: uuid });
const withdrawalCasePage = z.object({
  items: z.array(withdrawalItem).max(200),
  next_cursor: withdrawalCaseCursor.nullable(),
});
const lifecycleTypes = [
  "cancelled",
  "substituted_out",
  "emergency_day_released",
] as const;
const lifecycleEvent = z.object({
  id: uuid,
  claim_id: uuid,
  event_type: z.enum(lifecycleTypes),
  created_at: instant,
  job_claims: z.object({
    job_id: uuid,
    jobs: z.object({ title: z.string(), time_zone: z.string() }),
  }),
});
const upcomingAssignment = z.object({
  job_id: uuid,
  jobs: z.object({ title: z.string(), time_zone: z.string() }),
});

/** Page each desk view independently before expanding its visible withdrawals. */
export const withdrawalCasesQuery = (actor: string, history: boolean) =>
  infiniteQueryOptions({
    queryKey: ["assignment-withdrawals", actor, "cases", history],
    queryFn: async ({ signal, pageParam }) => {
      const { data, error, status } = await db()
        .rpc("assignment_withdrawal_cases", {
          p_history: history,
          ...(pageParam && {
            p_after_at: pageParam.at,
            p_after_id: pageParam.id,
          }),
        })
        .abortSignal(signal);
      signal.throwIfAborted();
      if (error) throwPagedReadError(error, status);
      return withdrawalCasePage.parse(data);
    },
    initialPageParam: null as z.infer<typeof withdrawalCaseCursor> | null,
    getNextPageParam: (page) => page.next_cursor,
    staleTime: 15000,
    retry: false,
  });

/** Read only event metadata. Existing claim and job RLS control readership. */
export const assignmentCaseHistoryQuery = (actor: string, page: number) =>
  queryOptions({
    queryKey: ["job-lifecycle", actor, "case-history", page],
    queryFn: async ({ signal }) => {
      const size = 25;
      const indexed = await nativeRead<unknown>(
        "assignment_case_rows",
        { p_actor: actor, p_page: page },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || indexed !== undefined) {
        const rows = z.array(lifecycleEvent).parse(indexed);
        return { events: rows.slice(0, size), hasMore: rows.length > size };
      }
      const start = page * size;
      const { data, error } = await db()
        .from("claim_events")
        .select(
          "id,claim_id,event_type,created_at,job_claims!inner(job_id,jobs!inner(title,time_zone))",
        )
        .in("event_type", [...lifecycleTypes])
        .order("created_at", { ascending: false })
        .order("id", { ascending: false })
        .range(start, start + size)
        .abortSignal(signal);
      if (error) throw error;
      const rows = z.array(lifecycleEvent).parse(data);
      return { events: rows.slice(0, size), hasMore: rows.length > size };
    },
    staleTime: 15000,
    retry: false,
  });

/** Keep the sickness picker to the actor's still-confirmed work with future unreleased sessions. */
export const upcomingAssignmentCasesQuery = (actor: string) =>
  queryOptions({
    queryKey: ["claims", actor, "upcoming-change-cases"],
    queryFn: async ({ signal }) => {
      const indexed = await nativeRead<unknown>(
        "assignment_case_rows",
        { p_actor: actor },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || indexed !== undefined)
        return z.array(upcomingAssignment).parse(indexed);
      const { data, error } = await db()
        .from("job_claims")
        .select(
          "job_id,jobs!inner(title,time_zone),assignment_sessions!inner(id)",
        )
        .eq("lecturer_id", actor)
        .eq("status", "confirmed")
        .gt("assignment_sessions.starts_at", new Date().toISOString())
        .is("assignment_sessions.released_at", null)
        .order("created_at", { ascending: false })
        .limit(100)
        .abortSignal(signal);
      if (error) throw error;
      return z.array(upcomingAssignment).parse(data);
    },
    staleTime: 15000,
    retry: false,
  });
