/** Session-bound RPC calls for company proposals and the management decision. */
import type { Session } from "@supabase/supabase-js";
import { z } from "zod";
import { checkedMutationSession } from "../auth/mutation-session";
import type { ChangeCandidate } from "./schema";
import type { SessionWindow } from "../jobs/session-schedule";

type Price = NonNullable<ChangeCandidate["customer_price"]>;

export type CompanyAssignmentChangeInput = {
  reason: string;
  source_version?: number;
  changes: {
    title?: string;
    location?: string;
    scope?: string;
    sessions?: SessionWindow[];
    gross_amount?: number;
    gross_total_amount?: number;
    rate_unit?: Price["rate_unit"];
  };
};

export async function submitCompanyAssignmentChange(
  initial: Session,
  claimId: string,
  payload: CompanyAssignmentChangeInput,
  requestId: string,
) {
  const { client, session } = await checkedMutationSession(
    initial.user.id,
    initial,
  );
  const { data, error } = await client
    .rpc("submit_company_assignment_change", {
      p_claim_id: claimId,
      p_payload: payload,
      p_request_id: requestId,
    })
    .setHeader("Authorization", `Bearer ${session.access_token}`);
  if (error) throw error;
  await checkedMutationSession(initial.user.id, initial);
  return z.uuid().parse(data);
}

export async function decideCompanyAssignmentChange(
  initial: Session,
  id: string,
  action: "approve" | "reject",
  version: number,
  note: string,
  requestId: string,
) {
  const { client, session } = await checkedMutationSession(
    initial.user.id,
    initial,
  );
  const { data, error } = await client
    .rpc("decide_company_assignment_change", {
      p_id: id,
      p_action: action,
      p_expected_version: version,
      p_note: note,
      p_request_id: requestId,
    })
    .setHeader("Authorization", `Bearer ${session.access_token}`);
  if (error) throw error;
  await checkedMutationSession(initial.user.id, initial);
  return z.uuid().parse(data);
}
