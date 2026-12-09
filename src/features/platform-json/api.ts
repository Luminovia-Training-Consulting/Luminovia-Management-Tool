/** Bind each configuration plan to the authenticated session that opened it. */
import type { Session } from "@supabase/supabase-js";
import { checkedMutationSession } from "../auth/mutation-session";
import { platformPlanResultSchema, type PlatformPlan } from "./contracts";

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
