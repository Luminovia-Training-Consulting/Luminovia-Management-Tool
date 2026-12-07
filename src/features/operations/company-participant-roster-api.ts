/** Read the participant roster and write its revision-checked class placements. */
import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import {
  type CompanyParticipant,
  companyParticipantsSchema,
} from "./company-participant-schema";

/** Match the same searchable, company-visible fields in both roster and placement views. */
export function matchesCompanyParticipant(
  person: CompanyParticipant,
  normalizedQuery: string,
) {
  return (
    !normalizedQuery ||
    [
      person.display_name,
      person.luminovia_user_id,
      person.company_reference,
      person.class_name,
    ].some((value) => value?.toLowerCase().includes(normalizedQuery))
  );
}

const access = z.object({
  organisation_id: z.uuid(),
  standard_enabled: z.boolean(),
});

export const companyParticipantAccessQuery = (
  actor: string,
  organisation: string,
) =>
  queryOptions({
    queryKey: ["company-participant-access", actor, organisation],
    queryFn: async () => {
      const { data, error } = await db().rpc("company_participant_access", {
        p_organisation_id: organisation,
      });
      if (error) throw error;
      return access.parse(data);
    },
    refetchInterval: 15000,
  });
export const companyParticipantsQuery = (actor: string, organisation: string) =>
  queryOptions({
    queryKey: ["company-participants", actor, organisation],
    queryFn: async () => {
      const { data, error } = await db().rpc("company_participants", {
        p_organisation_id: organisation,
      });
      if (error) throw error;
      return companyParticipantsSchema.parse(data ?? []);
    },
  });
export async function setCompanyParticipantClass(
  organisation: string,
  participant: string,
  classId: string | null,
  version: number,
) {
  requireOnline();
  const { error } = await db().rpc("set_company_participant_class", {
    p_organisation_id: organisation,
    p_user_id: participant,
    p_class_id: classId,
    p_expected_version: version,
  });
  if (error) throw error;
}
