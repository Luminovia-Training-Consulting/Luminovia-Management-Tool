import { nativeRead } from "../../lib/native-read";
/** Read and write a review row only under the native session that initiated it. */
import type { Session } from "@supabase/supabase-js";
import { z } from "zod";
import { checkedMutationSession } from "../auth/mutation-session";
import { throwPagedReadError } from "../../lib/paged-read";
import {
  intakeAgreementPageSchema,
  intakePageSchema,
  intakePayloadSchema,
  intakeRowSchema,
  type IntakeAgreementCursor,
  type IntakeDecision,
  type IntakeCursor,
  type IntakePayload,
  type IntakeRow,
  type IntakeStatus,
} from "./company-invoice-intake-schema";

type IntakeRpc =
  | "client_organisations"
  | "accounting_access"
  | "company_invoice_intake_candidates_page"
  | "company_invoice_intakes"
  | "submit_company_invoice_intake"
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
    if (
      operation === "company_invoice_intakes" ||
      operation === "company_invoice_intake_candidates_page"
    )
      throwPagedReadError(error, status);
    throw error;
  }
  await checkedMutationSession(session.user.id, session);
  signal?.throwIfAborted();
  return schema.parse(data);
}

/** Staff with an additional company role still select only their memberships here. */
export async function intakeCompanies(session: Session, signal: AbortSignal) {
  const checked = await checkedMutationSession(session.user.id, session);
  const companies = await nativeRead<unknown>(
    "organisation_directory",
    { p_lookup: "intake", user: session.user.id },
    signal,
    checked.session.access_token,
  );
  if (import.meta.env.PORTAL_STORAGE_ONLY || companies !== undefined) {
    await checkedMutationSession(session.user.id, session);
    signal.throwIfAborted();
    return z
      .array(z.object({ id: z.uuid(), name: z.string() }))
      .parse(companies);
  }
  const authorization = `Bearer ${checked.session.access_token}`;
  const memberships = await checked.client
    .from("client_organisation_memberships")
    .select("organisation_id")
    .eq("user_id", session.user.id)
    .is("removed_at", null)
    .setHeader("Authorization", authorization)
    .abortSignal(signal);
  if (memberships.error) throw memberships.error;
  const ids = z
    .array(z.object({ organisation_id: z.uuid() }))
    .parse(memberships.data);
  if (!ids.length) return [];
  const directory = await checked.client
    .rpc("client_organisations")
    .in(
      "id",
      ids.map(({ organisation_id }) => organisation_id),
    )
    .setHeader("Authorization", authorization)
    .abortSignal(signal);
  if (directory.error) throw directory.error;
  await checkedMutationSession(session.user.id, session);
  signal.throwIfAborted();
  const currentIds = new Set(ids.map(({ organisation_id }) => organisation_id));
  return z
    .array(z.object({ id: z.uuid(), name: z.string() }))
    .parse(directory.data)
    .filter(({ id }) => currentIds.has(id));
}

export const intakeReviewAccess = (session: Session, signal: AbortSignal) =>
  intakeRequest(
    session,
    "accounting_access",
    undefined,
    z.object({ can_review_company_invoice_intakes: z.boolean() }),
    signal,
  );

export const intakeAgreements = (
  session: Session,
  company: string,
  search: string,
  before: IntakeAgreementCursor | null,
  selected: string[],
  signal?: AbortSignal,
) =>
  intakeRequest(
    session,
    "company_invoice_intake_candidates_page",
    {
      p_organisation_id: company,
      p_search: search,
      p_before_at: before?.accepted_at ?? null,
      p_before_id: before?.claim_id ?? null,
      p_selected_ids: selected,
    },
    intakeAgreementPageSchema,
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

export const submitInvoiceIntake = (
  session: Session,
  company: string,
  payload: IntakePayload,
  key: string,
) =>
  intakeRequest(
    session,
    "submit_company_invoice_intake",
    {
      p_organisation_id: company,
      p_request_id: key,
      p_payload: intakePayloadSchema.parse(payload),
    },
    intakeRowSchema.refine((row) => row.organisation_id === company),
  );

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
