/** Resolve existing or newly provisioned company IDs for account and invitation forms. */
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { z } from "zod";
import { useRequestKey } from "../../lib/request-key";
import { db } from "../../lib/supabase";
import { accountOrganisationsQuery } from "./api";

export const newAccountOrganisation = "new-organisation";
const organisationId = z.uuid();

/** Validate the same selection for the submit button and the submit handler. */
export function validAccountOrganisation(
  selection: string,
  name: string,
  canCreate: boolean,
) {
  if (selection !== newAccountOrganisation)
    return organisationId.safeParse(selection).success;
  const length = name.trim().length;
  return canCreate && length > 0 && length <= 200;
}

/** Resolve creation before creating the account. The database returns the same company on a retry. */
export function useAccountOrganisation(actor: string, enabled: boolean) {
  const cache = useQueryClient();
  const request = useRequestKey();
  const [createdName, setCreatedName] = useState<string>();
  const organisations = useQuery({
    ...accountOrganisationsQuery(actor),
    enabled: enabled && Boolean(actor),
  });
  function valid(selection: string, name: string, canCreate: boolean) {
    return (
      validAccountOrganisation(selection, name, canCreate) &&
      (selection === newAccountOrganisation ||
        (organisations.isSuccess &&
          !organisations.isFetching &&
          organisations.data.some(({ id }) => id === selection)))
    );
  }
  async function resolve(selection: string, name: string, canCreate: boolean) {
    if (!valid(selection, name, canCreate)) throw new Error("invalid_request");
    if (selection !== newAccountOrganisation) return selection;
    const normalized = name.trim();
    const { data, error } = await db().rpc("create_account_organisation", {
      p_name: normalized,
      p_request_id: request.forInput(normalized),
    });
    if (error) throw new Error("organisation_create_failed");
    const id = organisationId.parse(data);
    setCreatedName(normalized);
    void cache.invalidateQueries({
      queryKey: ["account-organisations", actor],
    });
    void cache.invalidateQueries({ queryKey: ["operations"] });
    return id;
  }
  return { resolve, createdName, organisations, valid };
}
