/** Caller-scoped permanent-deletion HTTP boundary; no privileged credentials or table names. */
import { type QueryClient, queryOptions } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { z } from "zod";
import { accountRequest } from "../accounts/api";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import {
  contactChoice,
  deletionContactChoicesSchema,
} from "./contact-choices-schema";

const deletionAccessSchema = z.object({
  can_admin: z.boolean(),
  kinds: z.array(z.string()),
});
const deletionTargetSchema = z.object({
  id: z.string(),
  kind: z.string(),
  label: z.string(),
  owner_label: z.string().nullable(),
  can_delete: z.boolean(),
});
const deletionResourcesSchema = z.object({
  items: z.array(deletionTargetSchema),
  next_cursor: z.string().nullable(),
});
const contactReassignmentCounts = z.object({
  course_count: z.number().int().nonnegative(),
  company_default_count: z.number().int().nonnegative(),
});
const deletionPreviewSchema = z.object({
  plan_id: z.string(),
  kind: z.string(),
  id: z.string(),
  label: z.string(),
  counts: z.record(z.string(), z.number().int().nonnegative()),
  blockers: z.array(
    z.object({
      code: z.string(),
      kind: z.string(),
      count: z.number().int().nonnegative(),
    }),
  ),
  can_confirm: z.boolean(),
  expires_at: z.string().datetime({ offset: true }),
  course_reference_links: z
    .object({
      support_ticket_ids: z.array(z.uuid()).max(5),
      enquiry_id: z.uuid().nullable(),
    })
    .optional(),
  contact_reassignment: contactReassignmentCounts
    .extend({
      replacements: z.array(contactChoice).max(100),
      has_more: z.boolean(),
    })
    .optional(),
});
export type DeletionPreview = z.infer<typeof deletionPreviewSchema>;
const deletionOperationSchema = z.object({
  operation_id: z.string(),
  status: z.enum(["pending", "failed", "completed"]),
  kind: z.string(),
  id: z.string(),
});
export type DeletionOperation = z.infer<typeof deletionOperationSchema>;
export type DeletionAttempt = { plan: DeletionPreview; request: string };
export const deletionAttemptsQuery = (actor: string) =>
  queryOptions({
    queryKey: ["deletions", "attempts", actor],
    queryFn: async (): Promise<DeletionAttempt[]> => [],
    initialData: [] as DeletionAttempt[],
    enabled: false,
  });

/** Recover incomplete server operations after reload; private receipts are never persisted on disk. */
export const deletionReceiptsQuery = (actor: string) =>
  queryOptions({
    queryKey: ["deletions", "receipts", actor],
    queryFn: async ({ signal }): Promise<DeletionOperation[]> =>
      (
        await read(
          "deletions/operations",
          z.object({ items: z.array(deletionOperationSchema) }),
          signal,
        )
      ).items,
    initialData: [] as DeletionOperation[],
    refetchInterval: 30_000,
    staleTime: 0,
    retry: false,
  });

/** React Query cancels publication even when the Edge SDK cannot abort the HTTP transport. */
async function read<T>(
  path: string,
  schema: z.ZodType<T>,
  signal: AbortSignal,
) {
  signal.throwIfAborted();
  const result = schema.parse(await accountRequest(path));
  signal.throwIfAborted();
  return result;
}

export const deletionAccessQuery = (actor: string) =>
  queryOptions({
    queryKey: ["deletions", "access", actor],
    queryFn: ({ signal }) =>
      read("deletions/access", deletionAccessSchema, signal),
    staleTime: 0,
    refetchInterval: 15_000,
    retry: false,
  });
export const deletionResourcesQuery = (
  actor: string,
  kind: string,
  q: string,
  cursor: string | null,
) =>
  queryOptions({
    queryKey: ["deletions", "resources", actor, kind, q, cursor],
    queryFn: ({ signal }) =>
      read(
        `deletions/resources?${new URLSearchParams({ kind, q, ...(cursor === null ? {} : { cursor }), limit: "25" })}`,
        deletionResourcesSchema,
        signal,
      ),
    retry: false,
  });
/** Batch only the reads. Every confirmation still requires its own live plan. */
export async function fetchCoursePreviews(ids: string[], signal: AbortSignal) {
  requireOnline();
  signal.throwIfAborted();
  const { data, error } = await db()
    .rpc("preview_course_deletions", { p_ids: ids })
    .abortSignal(signal);
  signal.throwIfAborted();
  if (error) throw error;
  const plans = z
    .array(deletionPreviewSchema.nullable())
    .length(ids.length)
    .parse(data);
  if (
    plans.some(
      (plan, i) => plan && (plan.kind !== "course_run" || plan.id !== ids[i]),
    )
  )
    throw new Error("preview_target_mismatch");
  return plans;
}

/** Preview the exact target without authorizing a deletion. */
export async function fetchDeletionPreview(
  kind: string,
  id: string,
  signal: AbortSignal,
  expectedSession?: Session,
) {
  requireOnline();
  signal.throwIfAborted();
  const body = { kind, id };
  const result = deletionPreviewSchema.parse(
    expectedSession
      ? await accountRequest(
          "deletions/preview",
          "POST",
          body,
          signal,
          expectedSession,
        )
      : await accountRequest("deletions/preview", "POST", body, signal),
  );
  signal.throwIfAborted();
  if (result.kind !== kind || result.id !== id)
    throw new Error("preview_target_mismatch");
  return result;
}

export const deletionPreviewQuery = (actor: string, kind: string, id: string) =>
  queryOptions({
    queryKey: ["deletions", "preview", actor, kind, id],
    queryFn: ({ signal }) => fetchDeletionPreview(kind, id, signal),
    staleTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });

/** Browse active replacement names in one current, actor-owned review. */
export const deletionContactChoicesQuery = (
  actor: string,
  planId: string,
  search: string,
  after: string | null,
) =>
  queryOptions({
    queryKey: ["deletions", "contact-choices", actor, planId, search, after],
    queryFn: async ({ signal }) => {
      requireOnline();
      signal.throwIfAborted();
      const { data, error } = await db()
        .rpc("deletion_contact_choices", {
          p_plan_id: planId,
          p_search: search,
          p_after_id: after,
        })
        .abortSignal(signal);
      if (error) throw error;
      return deletionContactChoicesSchema.parse(data);
    },
    retry: false,
  });

/** Change only the references reviewed in this contact plan. Deletion needs fresh consent. */
export async function reassignOrganisationContact(
  plan: DeletionPreview,
  replacementId: string | null,
) {
  requireOnline();
  if (
    plan.kind !== "organisation_contact" ||
    !plan.contact_reassignment ||
    (replacementId !== null &&
      (!z.uuid().safeParse(replacementId).success ||
        (!plan.contact_reassignment.has_more &&
          !plan.contact_reassignment.replacements.some(
            ({ id }) => id === replacementId,
          ))))
  )
    throw new Error("invalid_request");
  const { data, error } = await db().rpc("reassign_organisation_contact", {
    p_plan_id: plan.plan_id,
    p_replacement_id: replacementId,
  });
  if (error) {
    if (isDatabasePermissionDenied(error))
      throw new Error("permission_required");
    if (["23503", "40001", "40P01", "55000"].includes(error.code))
      throw new Error("deletion_conflict");
    if (error.code === "22023") throw new Error("invalid_request");
    throw new Error("deletion_unavailable");
  }
  return contactReassignmentCounts.parse(data);
}

/** A retry of an uncertain confirmation retains the exact plan and request identity. */
export async function confirmDeletion(
  plan: DeletionPreview,
  request: string,
  expectedSession?: Session,
) {
  requireOnline();
  const body = {
    plan_id: plan.plan_id,
    request_id: request,
    confirmation: "DELETE",
  };
  const result = deletionOperationSchema.parse(
    expectedSession
      ? await accountRequest(
          "deletions/confirm",
          "POST",
          body,
          undefined,
          expectedSession,
        )
      : await accountRequest("deletions/confirm", "POST", body),
  );
  if (result.kind !== plan.kind || result.id !== plan.id)
    throw new Error("operation_target_mismatch");
  return result;
}

export async function resumeDeletion(operation: DeletionOperation) {
  requireOnline();
  const result = deletionOperationSchema.parse(
    await accountRequest(
      `deletions/operations/${encodeURIComponent(operation.operation_id)}`,
      "POST",
      {},
    ),
  );
  if (
    result.operation_id !== operation.operation_id ||
    result.kind !== operation.kind ||
    result.id !== operation.id
  )
    throw new Error("operation_target_mismatch");
  return result;
}

/** Prevent older in-flight reads from resurrecting metadata after confirmed completion. */
export async function refreshAfterDeletion(client: QueryClient) {
  const affected = {
    predicate: ({ queryKey }: { queryKey: readonly unknown[] }) =>
      queryKey[0] !== "deletions" || queryKey[1] === "resources",
  };
  await client.cancelQueries(affected);
  await client.invalidateQueries(affected);
}

export function deletionDenied(error: unknown) {
  return (
    error instanceof Error &&
    ["permission_required", "authentication_required"].includes(error.message)
  );
}
