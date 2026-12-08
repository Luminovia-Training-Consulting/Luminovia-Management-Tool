import { queryOptions } from "@tanstack/react-query";
import { db } from "../../lib/supabase";

import {
  timedExamSchema,
  timedExamNavigationSchema,
  examResultsSchema,
} from "./timed-exam-schema";

export const timedExamKey = (actor: string, course: string) =>
  ["timed-exam", actor, course] as const;
export const timedExamQuery = (actor: string, course: string) =>
  queryOptions({
    queryKey: timedExamKey(actor, course),
    gcTime: 0,
    refetchInterval: 5000,
    retry: false,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_exam_state", { p_run_id: course })
        .abortSignal(signal);
      if (error) throw error;
      return timedExamSchema.nullable().parse(data);
    },
  });

/** Follow eligibility and release changes without reading protected detail off-screen. */
export const timedExamNavigationQuery = (actor: string, course: string) =>
  queryOptions({
    queryKey: [...timedExamKey(actor, course), "navigation"] as const,
    gcTime: 0,
    refetchInterval: 5000,
    retry: false,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_exam_state", {
          p_run_id: course,
          p_projection: "navigation",
        })
        .abortSignal(signal);
      if (error) throw error;
      return timedExamNavigationSchema.nullable().parse(data);
    },
  });

/** Read either one course's released result or the authorised participant history. */
export const publishedExamResultsQuery = (
  actor: string,
  participant?: string,
  organisation?: string,
  run?: string,
) =>
  queryOptions({
    queryKey: ["published-exam-results", actor, participant, organisation, run],
    gcTime: 0,
    staleTime: 0,
    retry: false,
    queryFn: async () => {
      const args = {
        p_user_id: participant ?? null,
        p_organisation_id: organisation ?? null,
      };
      const { data, error } = await (run
        ? db().rpc("published_course_exam_results", { ...args, p_run_id: run })
        : db().rpc("published_course_exam_results", args));
      if (error) throw error;
      return examResultsSchema.parse(data);
    },
  });
