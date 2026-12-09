/** Bind each configuration plan to the authenticated session that opened it. */
import type { Session } from "@supabase/supabase-js";
import { checkedMutationSession } from "../auth/mutation-session";
import {
  platformPlanResultSchema,
  platformTargetsSchema,
  type PlatformPlan,
} from "./contracts";

export async function executePlatformPlan(
  initial: Session,
  document: PlatformPlan,
  requestId: string,
  apply: boolean,
) {
  const actor = initial.user.id;
  const { client, session } = await checkedMutationSession(actor, initial);
  const { data, error } = await client
    .rpc("platform_json_plan", {
      p_document: document,
      p_request_id: requestId,
      p_apply: apply,
    })
    .setHeader("Authorization", `Bearer ${session.access_token}`);
  if (error) throw error;
  await checkedMutationSession(actor, initial);
  return platformPlanResultSchema.parse(data);
}

/** Fetch only authorised IDs and labels; records themselves require a plan read. */
export async function platformTargets(
  initial: Session,
  kind: string,
  search: string,
  cursor: string | null,
  signal?: AbortSignal,
) {
  const { client, session } = await checkedMutationSession(
    initial.user.id,
    initial,
  );
  signal?.throwIfAborted();
  const response = client
    .rpc("platform_json_targets", {
      p_kind: kind,
      p_query: search || null,
      p_after_id: cursor,
      p_limit: 20,
    })
    .setHeader("Authorization", `Bearer ${session.access_token}`);
  const { data, error } = await (signal
    ? response.abortSignal(signal)
    : response);
  if (error) throw error;
  await checkedMutationSession(initial.user.id, initial);
  return platformTargetsSchema.parse(data);
}
