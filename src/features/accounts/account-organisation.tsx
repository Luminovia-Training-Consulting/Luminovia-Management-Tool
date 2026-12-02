/** Existing and newly provisioned company selection for account and invitation forms. */
import { useId } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ErrorState, Field } from "../../components/common";
import { accountOrganisationsQuery } from "./api";
import { newAccountOrganisation } from "./account-organisation-model";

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
