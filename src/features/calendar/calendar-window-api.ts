/** Calendar-only reads for the selected time window, scoped to the current account. */
import { compareInstantPoints, parseInstantPoint } from "../../lib/dates";
import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { readDirectoryPages } from "../../lib/paged-read";
import { db } from "../../lib/supabase";
import type { PersonalEvent } from "../../lib/types";

type CalendarWindow = { from: string; to: string };

const slot = z.object({
  id: z.uuid(),
  starts_at: z.iso.datetime({ offset: true }),
  ends_at: z.iso.datetime({ offset: true }),
});
const assignment = slot.extend({ job_claims: z.object({ job_id: z.uuid() }) });
const personal = slot.extend({
  user_id: z.uuid(),
  title: z.string(),
  description: z.string(),
  meeting_url: z.string(),
  time_zone: z.string(),
  recurrence_series_id: z.uuid().nullable(),
  edit_version: z.number().int(),
});

// Pin every page to the actor and the same half-open time window. Fall
// back only on an explicit missing function before accepting any native row.
async function calendarRows<T extends z.infer<typeof slot>>(
  actor: string,
  window: CalendarWindow,
  kind: "personal" | "assignments",
  schema: z.ZodType<T>,
  signal: AbortSignal,
) {
  const page = z.object({
    items: z.array(schema).max(250),
    has_more: z.boolean(),
  });
  const rows: T[] = [];
  for (;;) {
    signal.throwIfAborted();
    const previous = rows.at(-1);
    const { data, error } = await db()
      .rpc("personal_calendar_window", {
        p_actor: actor,
        p_kind: kind,
        p_from: window.from,
        p_to: window.to,
        p_after_at: previous?.starts_at,
        p_after_id: previous?.id,
      })
      .abortSignal(signal);
    signal.throwIfAborted();
    if (
      !import.meta.env.PORTAL_STORAGE_ONLY &&
      !previous &&
      error?.code === "PGRST202" &&
      error.message.includes("personal_calendar_window")
    )
      return undefined;
    if (error) throw error;
    const { items, has_more } = page.parse(data);
    rows.push(...items);
    if (!has_more) return rows;
    const next = items.at(-1);
    const at = parseInstantPoint(next?.starts_at ?? null);
    const last = parseInstantPoint(previous?.starts_at ?? null);
    if (
      !next ||
      !at ||
      (last &&
        (compareInstantPoints(at, last) < 0 ||
          (compareInstantPoints(at, last) === 0 && next.id <= previous!.id)))
    )
      throw new Error("invalid_calendar_cursor");
  }
}

/** Read private appointments overlapping the window, including ones that start earlier. */
export const privateCalendarEventsQuery = (
  actor: string,
  window: CalendarWindow,
) =>
  queryOptions({
    // Editing, importing and recurring-event actions invalidate this actor prefix.
    queryKey: ["events", actor, window.from, window.to],
    queryFn: async ({ signal }) => {
      const rows = await calendarRows(
        actor,
        window,
        "personal",
        personal,
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || rows !== undefined)
        return rows!;
      return readDirectoryPages<PersonalEvent>((start, end) =>
        db()
          .from("personal_events")
          .select(
            "id,user_id,title,description,meeting_url,starts_at,ends_at,time_zone,recurrence_series_id,edit_version",
          )
          .eq("user_id", actor)
          .lt("starts_at", window.to)
          .gt("ends_at", window.from)
          .order("starts_at")
          .order("id")
          .range(start, end)
          .abortSignal(signal),
      );
    },
  });

type AssignmentSlot = {
  id: string;
  starts_at: string;
  ends_at: string;
  job_claims: { job_id: string };
};

/** Fetch active assignment/course intervals; accepted fees never enter this result. */
export const calendarAssignmentsQuery = (
  actor: string,
  window: CalendarWindow,
  ownOnly = true,
) =>
  queryOptions({
    // Assignment and job mutations already invalidate the ["claims", actor] prefix.
    queryKey: ["claims", actor, "calendar", window.from, window.to],
    queryFn: async ({ signal }) => {
      const rows = await calendarRows(
        actor,
        window,
        "assignments",
        assignment,
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || rows !== undefined)
        return rows!;
      return readDirectoryPages<AssignmentSlot>((start, end) => {
        const query = db()
          .from("assignment_sessions")
          .select("id,starts_at,ends_at,job_claims!inner(job_id)")
          .eq("job_claims.status", "confirmed")
          .is("released_at", null)
          .lt("starts_at", window.to)
          .gt("ends_at", window.from);
        const scoped = ownOnly
          ? query.eq("lecturer_id", actor).eq("job_claims.lecturer_id", actor)
          : query;
        return scoped
          .order("starts_at")
          .order("id")
          .range(start, end)
          .abortSignal(signal);
      });
    },
  });

/** Deep links can jump to an assignment outside the current window without loading its history. */
export const calendarAssignmentStartQuery = (
  actor: string,
  assignment: string | null,
) => {
  const parsed = z.uuid().safeParse(assignment);
  const id = parsed.data;
  return queryOptions({
    queryKey: ["claims", actor, "calendar-start", id],
    enabled: parsed.success,
    queryFn: async ({ signal }) => {
      const result = await db()
        .rpc("calendar_assignment_start", {
          p_actor: actor,
          p_job_id: id!,
        })
        .abortSignal(signal);
      if (!result.error)
        return z.iso.datetime({ offset: true }).nullable().parse(result.data);
      if (
        import.meta.env.PORTAL_STORAGE_ONLY ||
        result.error.code !== "PGRST202" ||
        !result.error.message.includes("calendar_assignment_start")
      )
        throw result.error;
      signal.throwIfAborted();
      const { data, error } = await db()
        .from("assignment_sessions")
        .select("starts_at,job_claims!inner()")
        .eq("job_claims.status", "confirmed")
        .eq("job_claims.job_id", id!)
        .is("released_at", null)
        .order("starts_at")
        .limit(1)
        .abortSignal(signal)
        .maybeSingle<{ starts_at: string }>();
      if (error) throw error;
      return data?.starts_at ?? null;
    },
  });
};
