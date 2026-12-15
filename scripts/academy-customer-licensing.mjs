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

/** Verify append-only history, including receipts written by earlier operators. */
export function indexLicenceActions(registry, candidate) {
  const drafts = new Map(
    registry.drafts.map((receipt) => [receipt.draft.request_id, receipt]),
  );
  const latest = new Map();
  const actions = new Map();
  const termsByAction = new Map();
  const rows = registry.licences ?? [];
  const result = decideRegistry("history", {
    candidate,
    drafts: registry.drafts.map(projectDraft),
    licences: rows.map(
      ({
        request,
        installation_id,
        approval_sha256,
        tier,
        licence_sha256,
        envelope,
      }) => ({
        request: JSON.stringify(request),
        installation_id,
        approval_sha256,
        tier,
        licence_sha256,
        envelope,
      }),
    ),
  });
  const plans = candidate ? result?.plans : result;
  if (candidate && result?.conflict)
    throw new Error(
      "This licence action already has different approved terms.",
    );
  if (
    candidate &&
    (result?.conflict !== false ||
      ![result.existing_index, result.previous_index].every(
        (i) => i === null || (Number.isInteger(i) && rows[i]),
      ))
  )
    throw new Error("Invalid Academy registry conflict decision.");
  if (!Array.isArray(plans) || plans.length !== rows.length)
    throw new Error("Incomplete Academy licence history.");
  for (const [index, receipt] of rows.entries()) {
    const plan = readPlan(plans[index]);
    actions.set(receipt.request.action_id, receipt);
    termsByAction.set(receipt.request.action_id, plan.terms);
    latest.set(receipt.request.draft_request_id, receipt);
  }
  return {
    drafts,
    latest,
    actions,
    termsByAction,
    ...(candidate && {
      existing: rows[result.existing_index],
      previous: rows[result.previous_index],
    }),
  };
}
