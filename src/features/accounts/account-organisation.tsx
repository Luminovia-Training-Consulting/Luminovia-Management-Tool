/** Existing and newly provisioned company selection for account and invitation forms. */
import { useId, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { ErrorState, Field } from "../../components/common";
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
export function useAccountOrganisation(actor: string) {
  const cache = useQueryClient();
  const request = useRequestKey();
  const [createdName, setCreatedName] = useState<string>();
  async function resolve(selection: string, name: string, canCreate: boolean) {
    if (!validAccountOrganisation(selection, name, canCreate))
      throw new Error("invalid_request");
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
  return { resolve, createdName };
}

/** Allow the caller to keep the draft and choose when the organisation is created. */
export function AccountOrganisationField({
  actor,
  selection,
  name,
  canCreate,
  disabled,
  change,
  changeName,
}: {
  actor: string;
  selection: string;
  name: string;
  canCreate: boolean;
  disabled: boolean;
  change: (value: string) => void;
  changeName: (value: string) => void;
}) {
  const { t } = useTranslation("accounts");
  const id = useId();
  const organisations = useQuery(accountOrganisationsQuery(actor));
  return (
    <>
      <Field id={id} label={t("organisation")}>
        <select
          id={id}
          required
          value={selection}
          disabled={disabled || (!canCreate && !organisations.isSuccess)}
          onChange={(event) => change(event.currentTarget.value)}
        >
          <option value="">{t("choose")}</option>
          {canCreate && (
            <option value={newAccountOrganisation}>
              {t("newOrganisation")}
            </option>
          )}
          {organisations.isSuccess &&
            organisations.data.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
        </select>
        {organisations.isError && (
          <ErrorState retry={() => void organisations.refetch()} />
        )}
      </Field>
      {canCreate && selection === newAccountOrganisation && (
        <Field
          id={id + "-name"}
          label={t("newOrganisationName")}
          hint={t("newOrganisationHint")}
        >
          <input
            id={id + "-name"}
            autoComplete="organization"
            required
            maxLength={200}
            value={name}
            disabled={disabled}
            onChange={(event) => changeName(event.currentTarget.value)}
          />
        </Field>
      )}
    </>
  );
}
