import {
  decideRegistry,
  projectDraft,
  projectLicence,
} from "./academy-registry-operator.mjs";
import { z } from "zod";
import { reference } from "../src/features/branding/academy-licence-fields.ts";
import { digestSchema } from "./academy-customer-licensing.mjs";

const requestSchema = z.strictObject({
  version: z.literal(1),
  draft_request_id: z.uuidv4().toLowerCase(),
  licence_action_id: z.uuidv4().toLowerCase(),
  agreement_reference: reference,
  handover_reference: reference,
});

export const fulfilmentReceiptSchema = z.strictObject({
  request: requestSchema,
  handoff_sha256: digestSchema,
  licence_sha256: digestSchema,
  approval_sha256: digestSchema,
  confirmed_at: z.iso.datetime({ precision: 3 }),
});

export function parseFulfilmentRequest(input) {
  const request = requestSchema.safeParse(input);
  if (!request.success) throw new Error("Invalid private handover request.");
  return request.data;
}

export function handoffTarget({ draft, installation_id }) {
  return {
    installation_id,
    edition: draft.target.edition,
    portal_origin: draft.target.portal_origin,
    runtime_directory: draft.target.runtime_directory,
    source_revision: draft.licence.release_commit,
  };
}

export function indexFulfilments(registry, { drafts, actions }) {
  const confirmed = new Map();
  const entries = (registry.fulfilments ?? []).map((receipt) => {
    const { request } = receipt;
    const draft = drafts.get(request.draft_request_id);
    const licence = actions.get(request.licence_action_id);
    if (!draft || !licence)
      throw new Error("Missing Academy handover approval.");
    confirmed.set(request.draft_request_id, receipt);
    return {
      draft: projectDraft(draft),
      licence: projectLicence(licence),
      receipt,
      wire: JSON.stringify(request),
    };
  });
  if (decideRegistry("confirmed", { entries }) !== true)
    throw new Error("Invalid Academy handover history.");
  return confirmed;
}

export function planFulfilment(draft, request, licence, artifacts) {
  const plan = decideRegistry("fulfilment", {
    draft: projectDraft(draft),
    wire: JSON.stringify(request),
    licence: projectLicence(licence),
    artifacts: {
      handoff_sha256: artifacts.handoff_sha256,
      licence_exported: artifacts.licence_exported,
      licence_state: artifacts.licence_state,
    },
  });
  return {
    request,
    handoff_sha256: digestSchema.parse(plan?.handoff_sha256),
    licence_sha256: digestSchema.parse(plan?.licence_sha256),
    approval_sha256: digestSchema.parse(plan?.approval_sha256),
  };
}
