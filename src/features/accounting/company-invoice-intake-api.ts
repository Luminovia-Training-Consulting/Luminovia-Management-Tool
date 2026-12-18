/** Read and write a review row only under the native session that initiated it. */
import type { Session } from "@supabase/supabase-js";
import { z } from "zod";
import { checkedMutationSession } from "../auth/mutation-session";
import { throwPagedReadError } from "../../lib/paged-read";
import {
  intakePageSchema,
  intakeRowSchema,
  type IntakeDecision,
  type IntakeCursor,
  type IntakeRow,
  type IntakeStatus,
} from "./company-invoice-intake-schema";

type IntakeRpc =
  | "accounting_access"
  | "company_invoice_intakes"
  | "review_company_invoice_intake";

/** An explicit bearer token prevents ambient credentials changing mid-request. */
async function intakeRequest<T>(
  session: Session,
  operation: IntakeRpc,
  args: Record<string, unknown> | undefined,
  schema: z.ZodType<T>,
  signal?: AbortSignal,
) {
  const checked = await checkedMutationSession(session.user.id, session);
  const request = checked.client
    .rpc(operation, args)
    .setHeader("Authorization", `Bearer ${checked.session.access_token}`);
  const { data, error, status } = await (signal
    ? request.abortSignal(signal)
    : request);
  if (error) {
    if (operation === "company_invoice_intakes")
      throwPagedReadError(error, status);
    throw error;
  }
  await checkedMutationSession(session.user.id, session);
  signal?.throwIfAborted();
  return schema.parse(data);
}

export const intakeReviewAccess = (session: Session, signal: AbortSignal) =>
  intakeRequest(
    session,
    "accounting_access",
    undefined,
    z.object({ can_review_company_invoice_intakes: z.boolean() }),
    signal,
  );

export async function invoiceIntakes(
  session: Session,
  company: string | null,
  status: IntakeStatus | null,
  before: IntakeCursor | null,
  signal: AbortSignal,
) {
  const page = await intakeRequest(
    session,
    "company_invoice_intakes",
    {
      p_organisation_id: company,
      p_status: status,
      p_before_submitted_at: before?.submitted_at ?? null,
      p_before_id: before?.id ?? null,
    },
    intakePageSchema,
    signal,
  );
  if (
    page.items.some(
      (item) =>
        (company && item.organisation_id !== company) ||
        (status && item.status !== status),
    )
  )
    throw new Error("intake_scope_mismatch");
  return page;
}

export const decideInvoiceIntake = (
  session: Session,
  intake: IntakeRow,
  decision: IntakeDecision,
  reason: string,
  key: string,
) =>
  intakeRequest(
    session,
    "review_company_invoice_intake",
    {
      p_intake_id: intake.id,
      p_expected_version: intake.version,
      p_action: decision,
      p_reason: reason,
      p_request_id: key,
    },
    intakeRowSchema.refine(
      (row) =>
        row.id === intake.id &&
        row.organisation_id === intake.organisation_id &&
        row.status === (decision === "approve" ? "approved" : "rejected"),
    ),
  );
