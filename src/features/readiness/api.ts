/** Course preparation derives status from scoped server records; the browser edits requirements and receipts, never an authoritative readiness percentage. Actor-scoped memory queries validate server projections; online mutations carry reviewed versions and retry identities. */
import { type QueryClient, queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";

import {
  courseCardReadinessListSchema,
  readinessListSchema,
  readinessOverviewSchema,
  readinessReceiptSchema,
  type SettingsInput,
  type TaskInput,
} from "./schema";
export type {
  CourseReadiness,
  ReadinessTask,
  ReadinessSettings,
} from "./schema";

export const readinessQuery = (actor: string, run?: string) =>
  queryOptions({
    queryKey: ["readiness", actor, run ?? "overview"],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_readiness", { p_course_run_id: run ?? null })
        .abortSignal(signal);
      if (error) throw error;
      return readinessListSchema.parse(data);
    },
    staleTime: 10000,
    refetchInterval: 30000,
    retry: false,
  });

/** Exclude ended courses on the server unless the actor asks to include them. */
export const readinessOverviewQuery = (actor: string, includePast: boolean) =>
  queryOptions({
    queryKey: ["readiness", actor, "overview", includePast],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_readiness_overview", { p_include_past: includePast })
        .abortSignal(signal);
      if (error) throw error;
      return readinessOverviewSchema.parse(data);
    },
    staleTime: 10000,
    refetchInterval: 30000,
    retry: false,
  });

export const courseCardReadinessQuery = (actor: string, ids: string[]) =>
  queryOptions({
    queryKey: ["readiness", actor, "card-summary", ids],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_card_readiness", { p_course_run_ids: ids })
        .abortSignal(signal);
      if (error) throw error;
      return courseCardReadinessListSchema.parse(data);
    },
    staleTime: 15000,
    retry: false,
  });

async function result(request: PromiseLike<{ data: unknown; error: unknown }>) {
  const { data, error } = await request;
  if (error) throw error;
  return readinessReceiptSchema.parse(data);
}

/** Submit the reviewed policy version; conflicts require a deliberate reload rather than overwriting current settings. */
export function saveReadinessSettings(
  run: string,
  values: SettingsInput,
  version: number,
  request: string,
) {
  requireOnline();
  return result(
    db().rpc("save_readiness_settings", {
      p_course_run_id: run,
      p_payload: values,
      p_expected_version: version,
      p_request_id: request,
    }),
  );
}

/** Create or version an assigned task with an actor-bound retry key; the server validates responsibility. */
export function saveReadinessTask(
  run: string,
  task: string | null,
  values: TaskInput,
  version: number,
  request: string,
) {
  requireOnline();
  return result(
    db().rpc("save_readiness_task", {
      p_course_run_id: run,
      p_task_id: task,
      p_payload: values,
      p_expected_version: version,
      p_request_id: request,
    }),
  );
}

/** Record or revoke task completion through the authorised assignee/management transition. */
export function completeReadinessTask(
  task: string,
  completed: boolean,
  version: number,
  request: string,
) {
  requireOnline();
  return result(
    db().rpc("complete_readiness_task", {
      p_task_id: task,
      p_completed: completed,
      p_expected_version: version,
      p_request_id: request,
    }),
  );
}

/** Record the assigned lecturer's receipt for the exact published instruction version. */
export function acknowledgeCourseInstructions(
  run: string,
  version: number,
  request: string,
) {
  requireOnline();
  return result(
    db().rpc("acknowledge_course_instructions", {
      p_course_run_id: run,
      p_instruction_version: version,
      p_request_id: request,
    }),
  );
}

/** Confirm preparation for the actor's own current allocation on this teaching day. */
export async function markCourseDayPrepared(
  run: string,
  day: string,
  scheduleKey: string,
) {
  requireOnline();
  const { error } = await db().rpc("mark_course_day_prepared", {
    p_run_id: run,
    p_day: day,
    p_schedule_key: scheduleKey,
  });
  if (error) throw error;
  return day;
}

/** Record management's review against the current course settings version. */
export function confirmCourseSessions(
  run: string,
  version: number,
  request: string,
) {
  requireOnline();
  return result(
    db().rpc("confirm_course_sessions", {
      p_course_run_id: run,
      p_expected_version: version,
      p_request_id: request,
    }),
  );
}

/** Bind the lecturer's access confirmation to their current allocation and delivery details. */
export function setCourseAccessPrepared(
  run: string,
  accessKey: string,
  prepared: boolean,
) {
  requireOnline();
  return result(
    db().rpc("set_course_access_prepared", {
      p_run_id: run,
      p_access_key: accessKey,
      p_prepared: prepared,
    }),
  );
}

/** Record the deliberate no-exam decision against the version presented to this actor. */
export async function confirmCourseWithoutExam(run: string, version: number) {
  requireOnline();
  const { data, error } = await db().rpc("confirm_course_without_exam", {
    p_run_id: run,
    p_expected_version: version,
  });
  if (error) throw error;
  return z.number().int().positive().parse(data);
}

/** Link the author's exact scanned upload to the reviewed outline revision. */
export async function saveCourseTeachingOutline(
  run: string,
  version: string,
  revision: number,
) {
  requireOnline();
  const { data, error } = await db().rpc("save_course_teaching_outline", {
    p_run_id: run,
    p_version_id: version,
    p_expected_revision: revision,
  });
  if (error) throw error;
  return z.number().int().positive().parse(data);
}

/** Re-fetch derived readiness and associated course state after confirmed operations. */
export async function refreshReadiness(client: QueryClient) {
  await Promise.all([
    client.invalidateQueries({ queryKey: ["readiness"] }),
    client.invalidateQueries({ queryKey: ["course-start"] }),
  ]);
}

/** Only an HTTPS URL without embedded credentials is rendered as an external link. */
/** Permit only safe HTTPS meeting links; authored text can never become an executable or credential-bearing destination. */
export function meetingHref(value: string) {
  try {
    const url = new URL(value);
    return url.protocol === "https:" && !url.username && !url.password
      ? url.href
      : null;
  } catch {
    return null;
  }
}
