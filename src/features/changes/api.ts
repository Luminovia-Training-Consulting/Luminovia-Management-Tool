/** Typed frontend boundary for persisted assignment amendments. Every read uses
 * the current actor cache; writes require confirmed online RPC responses and
 * leave the accepted original claim untouched. */
import { queryOptions, type QueryClient } from "@tanstack/react-query";
import { z } from "zod";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";
import { refreshJobState } from "../jobs/lifecycle-api";
import {
  assignmentChangeCasePageSchema,
  assignmentChangeSchema,
  candidateSchema,
  type AssignmentChangeAction,
  type AssignmentChangeCaseCursor,
  type AssignmentSnapshot,
} from "./schema";
export type {
  AssignmentChange,
  AssignmentSnapshot,
  ChangeCandidate,
} from "./schema";
const uuid = z.string().uuid();
type SessionInterval = { starts_at: string; ends_at: string };
export interface ChangeInput {
  reason: string;
  changes:
    | { retire_session_id: string }
    | {
        direct_fee_correction: true;
        amount: number;
        total_amount: number;
        rate_unit?: NonNullable<AssignmentSnapshot["rate_unit"]>;
      }
    | { direct_schedule_correction: true; sessions: SessionInterval[] }
    | {
        retire_session_id?: never;
        direct_fee_correction?: never;
        direct_schedule_correction?: never;
        sessions?: SessionInterval[];
        location?: string;
        scope?: string;
        terms?: string;
        cancel?: boolean;
        amount?: number;
        total_amount?: number;
        rate_unit?: string;
      };
}
/** Fetch the current permission-checked detail and the exact action version. */
export const changeDetailQuery = (actor: string, id: string | undefined) =>
  queryOptions({
    queryKey: ["assignment-changes", actor, "detail", id ?? null],
    queryFn: async ({ signal }) => {
      if (!id) throw new Error("Assignment change ID required");
      const { data, error } = await db()
        .rpc("assignment_changes", { p_id: id })
        .abortSignal(signal);
      if (error) throw error;
      return z.array(assignmentChangeSchema).parse(data);
    },
    enabled: Boolean(id),
    staleTime: 10000,
    refetchInterval: 30000,
    retry: false,
  });

type ChangeCasePageScope = {
  history: boolean | null;
  jobId?: string;
  claimId?: string;
  cursor?: AssignmentChangeCaseCursor;
};

/** Revalidate the displayed page. Previous cursor pages remain actor-scoped
 * and are reread when opened after the normal stale interval. */
export const changeCasePageQuery = (
  actor: string,
  { history, jobId, claimId, cursor }: ChangeCasePageScope,
) =>
  queryOptions({
    queryKey: [
      "assignment-changes",
      actor,
      "cases",
      history,
      jobId ?? null,
      claimId ?? null,
      cursor?.at ?? null,
      cursor?.id ?? null,
    ],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("assignment_change_cases_page", {
          p_history: history,
          ...(jobId && { p_job_id: jobId }),
          ...(claimId && { p_claim_id: claimId }),
          ...(cursor && { p_after_at: cursor.at, p_after_id: cursor.id }),
        })
        .abortSignal(signal);
      if (error) throw error;
      return assignmentChangeCasePageSchema.parse(data);
    },
    staleTime: 10000,
    refetchInterval: 30000,
    retry: false,
  });
/** Candidate discovery is convenience only; eligibility is checked again at
 * draft creation and atomically at apply, including newly added conflicts. */
export const changeCandidatesQuery = (
  actor: string,
  scope?: { jobId: string | null; claimId?: string },
) =>
  queryOptions({
    queryKey: scope
      ? [
          "changeable-assignments",
          actor,
          "exact",
          scope.jobId,
          scope.claimId ?? null,
        ]
      : ["changeable-assignments", actor],
    queryFn: async ({ signal }) => {
      if (
        scope &&
        ((scope.jobId && !uuid.safeParse(scope.jobId).success) ||
          (scope.claimId && !uuid.safeParse(scope.claimId).success))
      )
        return [];
      const client = db();
      const request = scope
        ? client.rpc("changeable_assignments_for_link", {
            p_job_id: scope.jobId,
            p_claim_id: scope.claimId ?? null,
          })
        : client.rpc("changeable_assignments");
      const { data, error } = await request.abortSignal(signal);
      if (error) throw error;
      return z.array(candidateSchema).parse(data);
    },
    staleTime: 10000,
    retry: false,
  });
/** Persist an own versioned draft; the caller retains its request UUID for an
 * unchanged uncertain retry. The server captures and fingerprints originals. */
export async function saveAssignmentChange(
  id: string | null,
  claim: string,
  payload: ChangeInput,
  version: number,
  request: string,
) {
  requireOnline();
  const { data, error } = await db().rpc("save_assignment_change", {
    p_id: id,
    p_claim_id: claim,
    p_payload: payload,
    p_expected_version: version,
    p_request_id: request,
  });
  if (error) throw error;
  return uuid.parse(data);
}
/** Request a single audited state transition. Both consent and apply bind the
 * exact server version; a rejected/invalid response never confirms a mutation. */
export async function changeAssignmentAction(
  id: string,
  action: AssignmentChangeAction,
  version: number,
  note: string,
  request: string,
) {
  requireOnline();
  const { data, error } = await db().rpc("assignment_change_action", {
    p_id: id,
    p_action: action,
    p_expected_version: version,
    p_note: note,
    p_request_id: request,
  });
  if (error) throw error;
  return uuid.parse(data);
}
/** A committed amendment affects calendar, current quote, finance and readiness.
 * Invalidate their established cache prefixes only after server confirmation. */
export function refreshAssignmentChanges(client: QueryClient) {
  return refreshJobState(client);
}
