/** DTOs for protected offer pricing and the lecturer's own accepted amounts. */
import { z } from "zod";
import { db } from "../../lib/supabase";

import {
  trainingCommercialPresetSchema,
  trainingOfferCompensationSchema,
  trainingAssignmentCompensationSchema,
  type TrainingPlan,
  type CommercialPreset,
} from "./training-commercial-types";
export {
  componentKinds,
  componentBases,
  commissionTreatments,
  type TrainingComponent,
  type TrainingPlan,
  type CompensationProjection,
  type CommercialPreset,
} from "./training-commercial-types";

export function trainingOfferCompensationKey(actor: string, jobId: string) {
  return ["training-offer-compensation", actor, jobId] as const;
}
export function trainingCommercialPresetsKey(
  actor: string,
  organisationId: string,
) {
  return ["training-commercial-presets", actor, organisationId] as const;
}
export async function trainingOfferCompensation(
  jobId: string,
  action: "read" | "preview" | "save",
  expectedVersion: number | null = null,
  payload: TrainingPlan | null = null,
) {
  const { data, error } = await db().rpc("training_offer_compensation", {
    p_job_id: jobId,
    p_action: action,
    p_expected_version: expectedVersion,
    p_payload: payload,
  });
  if (error) throw error;
  return trainingOfferCompensationSchema.nullable().parse(data);
}

export async function trainingCommercialPresets(organisationId: string) {
  const { data, error } = await db().rpc("training_commercial_presets", {
    p_organisation_id: organisationId,
    p_action: "list",
  });
  if (error) throw error;
  return z.array(trainingCommercialPresetSchema).parse(data);
}
export async function changeTrainingCommercialPreset(
  organisationId: string,
  action: "save" | "archive",
  original: CommercialPreset | undefined,
  draft: Pick<
    CommercialPreset,
    "name" | "currency" | "configuration" | "base_rate" | "rate_unit"
  > | null,
) {
  const { data, error } = await db().rpc("training_commercial_presets", {
    p_organisation_id: organisationId,
    p_action: action,
    p_preset_id: original?.id ?? null,
    p_expected_revision: original?.revision ?? 0,
    p_payload: draft,
  });
  if (error) throw error;
  return trainingCommercialPresetSchema.parse(data);
}
export async function trainingAssignmentCompensation(claimId: string) {
  const { data, error } = await db().rpc(
    "training_assignment_compensation",
    {
      p_claim_id: claimId,
    },
    { get: true },
  );
  if (error) throw error;
  return trainingAssignmentCompensationSchema.nullable().parse(data);
}
