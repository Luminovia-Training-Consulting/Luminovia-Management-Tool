/** Execute reviewed deletions through the existing per-resource worker. */
import type { QueryClient } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import {
  confirmDeletion,
  deletionAccessQuery,
  deletionAttemptsQuery,
  deletionDenied,
  deletionReceiptsQuery,
  refreshAfterDeletion,
  type DeletionAttempt,
  type DeletionOperation,
  type DeletionPreview,
} from "./api";

const maximumBulkCourseDeletions = 50;

export type BulkDeletionResult = {
  completed: string[];
  stopped?: {
    id: string;
    reason: "pending" | "failed" | "error";
    error?: unknown;
  };
};

/** Preserve course callers while sharing plan and receipt handling with files. */
export function executeBulkCourseDeletion(
  client: QueryClient,
  actor: string,
  plans: readonly DeletionPreview[],
  signal?: AbortSignal,
  onProgress?: (completed: number) => void,
  session?: Session,
) {
  return executeBulkDeletion(
    client,
    actor,
    "course_run",
    plans,
    signal,
    session,
    onProgress,
  );
}

/** Validate every plan, then submit each exact target through its own worker. */
export async function executeBulkDeletion(
  client: QueryClient,
  actor: string,
  kind: "course_run" | "document",
  plans: readonly DeletionPreview[],
  signal?: AbortSignal,
  expectedSession?: Session,
  onProgress?: (completed: number) => void,
): Promise<BulkDeletionResult> {
  const completed: string[] = [];
  const stop = (
    id: string,
    reason: NonNullable<BulkDeletionResult["stopped"]>["reason"],
    error?: unknown,
  ): BulkDeletionResult => ({
    completed,
    stopped: { id, reason, error },
  });
  const attemptsKey = deletionAttemptsQuery(actor).queryKey;
  const receiptsKey = deletionReceiptsQuery(actor).queryKey;
  const reviewed = new Set<string>();
  let receivedWorkerReceipt = false;
  const getAttempt = (plan: DeletionPreview) =>
    client
      .getQueryData<DeletionAttempt[]>(attemptsKey)
      ?.find((entry) => sameTarget(entry.plan, plan));
  const getReceipt = (plan: DeletionPreview) =>
    client
      .getQueryData<DeletionOperation[]>(receiptsKey)
      ?.find((entry) => sameTarget(entry, plan));
  const removeAttempt = (attempt: DeletionAttempt) =>
    client.setQueryData<DeletionAttempt[]>(attemptsKey, (entries = []) =>
      entries.filter((entry) => entry.request !== attempt.request),
    );

  // Validate the whole selection before submitting the first irreversible request.
  for (const plan of plans) {
    const attempt = getAttempt(plan);
    const receipt = getReceipt(plan);
    if (
      (kind === "course_run" && plans.length > maximumBulkCourseDeletions) ||
      plan.kind !== kind ||
      !plan.can_confirm ||
      plan.blockers.length ||
      reviewed.has(plan.id)
    )
      return stop(plan.id, "error", new Error("confirmation_required"));
    if (receipt && receipt.status !== "completed")
      return stop(plan.id, receipt.status);
    if (attempt && attempt.plan.plan_id !== plan.plan_id)
      return stop(plan.id, "error", new Error("previous_confirmation_pending"));
    if (!receipt && !attempt && !(Date.parse(plan.expires_at) > Date.now()))
      return stop(plan.id, "error", new Error("preview_expired"));
    reviewed.add(plan.id);
  }

  try {
    for (const plan of plans) {
      if (signal?.aborted) return stop(plan.id, "error", signal.reason);

      const receipt = getReceipt(plan);
      if (receipt?.status === "completed") {
        completed.push(plan.id);
        onProgress?.(completed.length);
        continue;
      }
      if (receipt) return stop(plan.id, receipt.status);

      const existing = getAttempt(plan);
      if (existing && existing.plan.plan_id !== plan.plan_id)
        return stop(
          plan.id,
          "error",
          new Error("previous_confirmation_pending"),
        );
      if (!existing && !(Date.parse(plan.expires_at) > Date.now()))
        return stop(plan.id, "error", new Error("preview_expired"));

      const attempt = existing ?? { plan, request: crypto.randomUUID() };
      if (!existing)
        client.setQueryData<DeletionAttempt[]>(attemptsKey, (entries = []) => [
          ...entries,
          attempt,
        ]);

      let result;
      try {
        result = expectedSession
          ? await confirmDeletion(
              attempt.plan,
              attempt.request,
              expectedSession,
            )
          : await confirmDeletion(attempt.plan, attempt.request);
      } catch (error) {
        if (
          error instanceof Error &&
          (["invalid_request", "deletion_conflict"].includes(error.message) ||
            (!existing &&
              ["offline", "account_changed"].includes(error.message)))
        )
          removeAttempt(attempt);
        if (deletionDenied(error))
          void client.invalidateQueries({
            queryKey: deletionAccessQuery(actor).queryKey,
          });
        return stop(plan.id, "error", error);
      }

      await client.cancelQueries({ queryKey: receiptsKey });
      receivedWorkerReceipt = true;
      removeAttempt(attempt);
      client.setQueryData<DeletionOperation[]>(receiptsKey, (entries = []) => [
        ...entries.filter(
          (entry) => entry.operation_id !== result.operation_id,
        ),
        result,
      ]);
      // A confirmed operation can still need cleanup. Preserve its receipt and
      // let the existing resume flow handle it before starting another target.
      if (result.status !== "completed") return stop(plan.id, result.status);
      completed.push(plan.id);
      onProgress?.(completed.length);
    }
    return { completed };
  } finally {
    // A worker receipt may also fence a pending target. Refresh dependent
    // views in the background so their reads cannot hold the confirmation dialog.
    if (completed.length || receivedWorkerReceipt)
      void refreshAfterDeletion(client);
  }
}

function sameTarget(
  first: Pick<DeletionPreview, "kind" | "id">,
  second: Pick<DeletionPreview, "kind" | "id">,
) {
  return first.kind === second.kind && first.id === second.id;
}
