import { useIsMutating } from "@tanstack/react-query";
import { db } from "../../lib/supabase";

export interface ManagedProfile {
  display_name: string;
  locale: string;
  time_zone: string;
}

export const profileOperationKey = (
  actor: string,
  id: string,
  organisationId?: string,
) => ["managed-profile-operation", actor, id, organisationId] as const;

export const profileReadKey = (
  actor: string,
  id: string,
  organisationId?: string,
) =>
  organisationId
    ? (["company-participant-profile", actor, organisationId, id] as const)
    : (["managed-profile", actor, id] as const);

/** Keep a profile dialog open while its actor and target have a pending write or refresh. */
export function useManagedProfileBusy(
  actor: string,
  id: string,
  organisationId?: string,
) {
  return (
    useIsMutating({
      mutationKey: profileOperationKey(actor, id, organisationId),
      exact: true,
    }) > 0
  );
}

export async function loadManagedProfile(id: string) {
  const result = await db().rpc("managed_profile", { p_user_id: id });
  if (result.error || !result.data)
    throw result.error ?? new Error("not_found");
  return result.data as ManagedProfile;
}

export async function loadCompanyParticipantProfile(
  id: string,
  organisationId: string,
  signal?: AbortSignal,
) {
  const query = db().rpc("company_participant_profile", {
    p_user_id: id,
    p_organisation_id: organisationId,
  });
  const { data, error } = await (signal ? query.abortSignal(signal) : query);
  if (error?.code === "42501") return null;
  if (error) throw error;
  return data as ManagedProfile | null;
}
