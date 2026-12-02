/** Existing and newly provisioned company selection for account and invitation forms. */
import { useId } from "react";
import { useTranslation } from "react-i18next";
import { ErrorState, Field } from "../../components/common";
import {
  newAccountOrganisation,
  type useAccountOrganisation,
} from "./account-organisation-model";

/** Allow the caller to keep the draft and choose when the organisation is created. */
export function AccountOrganisationField({
  organisations,
  selection,
  name,
  canCreate,
  disabled,
  change,
  changeName,
}: {
  organisations: ReturnType<typeof useAccountOrganisation>["organisations"];
  selection: string;
  name: string;
  canCreate: boolean;
  disabled: boolean;
  change: (value: string) => void;
  changeName: (value: string) => void;
}) {
  const { t } = useTranslation("accounts");
  const id = useId();
  const creating = canCreate && selection === newAccountOrganisation;
  const existing =
    organisations.isSuccess &&
    organisations.data.some(({ id }) => id === selection);
  const checking = organisations.isPending || organisations.isFetching;
  const hint =
    checking && !creating
      ? t("organisationSelectionLoading")
      : selection && !creating && !existing && organisations.isSuccess
        ? t("organisationSelectionUnavailable")
        : undefined;
  return (
    <>
      <Field id={id} label={t("organisation")} hint={hint}>
        <select
          id={id}
          required
          value={creating || existing ? selection : ""}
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
      {creating && (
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
