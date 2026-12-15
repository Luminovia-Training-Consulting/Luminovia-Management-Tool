/** Validate current licence requests and preserve the audit chain of recorded v1 receipts. */
import { createHash } from "node:crypto";
import { z } from "zod";
import {
  licenceLimits,
  reference,
  releaseCommit,
} from "../src/features/branding/academy-licence-fields.ts";
import {
  decideRegistry,
  projectDraft,
  projectLicence,
  readPlan,
} from "./academy-registry-operator.mjs";

export const digestSchema = z.string().regex(/^[a-f0-9]{64}$/);

const instant = z.iso.datetime({ precision: 3 });
const requestId = z.uuidv4().toLowerCase();
const currentActions = z.enum(["initial-licensed", "adopt-licensed", "renew"]);
const recordedV1Actions = z.enum([
  ...currentActions.options,
  "initial-trial",
  "adopt-trial",
  "convert-trial",
]);
const envelopeSchema = z
  .string()
  .max(16384)
  .regex(/^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]{86}$/);
const recordedV1Request = z.strictObject({
  version: z.literal(1),
  action_id: requestId,
  draft_request_id: requestId,
  action: recordedV1Actions,
  preceding_licence_sha256: digestSchema.nullable(),
  existing_licence_sha256: digestSchema.nullable().default(null),
  agreement_reference: reference,
  release_commit: releaseCommit,
  limits: licenceLimits,
  issued_at: instant,
  starts_at: instant,
  expires_at: instant,
  grace_until: instant,
});

// Keep the original field order for already approved v1 request digests.
const licenceRequestSchema = recordedV1Request
  .extend({
    version: z.union([z.literal(1), z.literal(2)]),
    action: currentActions,
    lms_package: z.enum(["standard", "premium"]).optional(),
  })
  .refine(
    (request) => request.version === 2 || request.lms_package === undefined,
  );

export const licenceReceiptSchema = z.strictObject({
  request: z.union([licenceRequestSchema, recordedV1Request]),
  installation_id: z.uuid(),
  tier: z.enum(["trial", "licensed"]),
  approval_sha256: digestSchema,
  recorded_at: instant,
  licence_sha256: digestSchema,
  envelope: envelopeSchema,
});

export const sha256 = (value) =>
  createHash("sha256").update(value).digest("hex");

/** Accept eligible new actions only, before any signing or registry write. */
export function parseLicenceRequest(input) {
  const parsed = licenceRequestSchema.safeParse(input);
  if (!parsed.success)
    throw new Error("Invalid private licence request fields or version.");
  return parsed.data;
}

/** Calculate the reviewed transition for the licensed terms issued by the CLI. */
export function planLicenceAction(receipt, input, previous) {
  const request = parseLicenceRequest(input);
  return readPlan(
    decideRegistry("licence", {
      draft: projectDraft(receipt),
      wire: JSON.stringify(request),
      previous: projectLicence(previous),
    }),
  );
}

function historyInput(registry) {
  return {
    drafts: registry.drafts.map(projectDraft),
    licences: (registry.licences ?? []).map(
      ({
        request,
        installation_id,
        approval_sha256,
        tier,
        licence_sha256,
        recorded_at,
        envelope,
      }) => ({
        request: JSON.stringify(request),
        installation_id,
        approval_sha256,
        tier,
        licence_sha256,
        recorded_at,
        envelope,
      }),
    ),
  };
}

// The native operator validates the complete chain and projects only the
// reviewed action and its original predecessor. Keep signing keys local.
export function reviewLicence(registry, request) {
  const result = decideRegistry("licence-review", {
    ...historyInput(registry),
    wire: JSON.stringify(request),
  });
  if (result?.missing_draft)
    throw new Error("This licence request needs an approved academy draft.");
  if (result?.conflict)
    throw new Error("This licence action already has different approved terms.");
  const rows = registry.licences ?? [];
  if (result?.conflict !== false)
    throw new Error("Invalid Academy registry conflict decision.");
  const existing = selected(rows, result.existing_index);
  const previous = selected(rows, result.previous_index);
  const plan = readPlan(result.plan);
  if (
    result.summary?.action_id !== request.action_id ||
    result.summary.draft_request_id !== request.draft_request_id ||
    result.summary.approval !== "ISSUE " + plan.approval_sha256 ||
    (existing && existing.request.action_id !== request.action_id) ||
    (previous && previous.licence_sha256 !== request.preceding_licence_sha256)
  )
    throw new Error("Invalid Academy licence summary.");
  return {
    ...plan,
    request,
    existing,
    previous,
    previousTerms: previous && readPlan(result.previous_plan).terms,
    summary: result.summary,
  };
}

export function licenceHistoryForDraft(registry, draftId) {
  const history = decideRegistry("licence-history", {
    ...historyInput(registry),
    draft_id: draftId,
  });
  if (history === null)
    throw new Error("The approved academy draft could not be found.");
  if (!Array.isArray(history) || history.some((row) => row.draft_request_id !== draftId))
    throw new Error("Invalid Academy licence summary.");
  return history;
}

// A registry index is only valid for the snapshot used by this call.
function selected(rows, index) {
  if (index === null) return undefined;
  if (!Number.isInteger(index) || !rows?.[index])
    throw new Error("Invalid Academy registry index.");
  return rows[index];
}

export function licenceForExport(registry, actionId) {
  const result = decideRegistry("licence-export", {
    ...historyInput(registry),
    action_id: actionId,
  });
  const receipt = selected(registry.licences, result?.index);
  if (!receipt || receipt.request.action_id !== actionId)
    throw new Error("The approved licence action could not be found.");
  return receipt;
}

export function readFulfilmentState(registry, draftId) {
  const result = decideRegistry("handover-state", {
    ...historyInput(registry),
    draft_id: draftId,
    fulfilments: (registry.fulfilments ?? []).map((receipt) => ({
      receipt,
      wire: JSON.stringify(receipt.request),
    })),
  });
  const draft = registry.drafts.find((row) => row.draft.request_id === draftId);
  if (!draft || result === null)
    throw new Error("The approved customer draft could not be found.");
  const licence = selected(registry.licences, result.licence_index);
  const confirmed = selected(registry.fulfilments, result.confirmed_index);
  if (
    (licence && licence.request.draft_request_id !== draftId) ||
    (confirmed && confirmed.request.draft_request_id !== draftId)
  )
    throw new Error("Invalid Academy handover history.");
  return {
    draft,
    licence,
    terms: licence && readPlan(result.plan).terms,
    confirmed,
  };
}
