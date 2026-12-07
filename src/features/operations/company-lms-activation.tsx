import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { companyLmsActivationSchema } from "./company-premium-schema";
import { ErrorState, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { db } from "../../lib/supabase";
import { useOnline, requireOnline } from "../../lib/online";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import "./i18n";

export function CompanyLmsActivation({
  actor,
  organisationId,
  name,
}: {
  actor: string;
  organisationId: string;
  name: string;
}) {
  const { t } = useTranslation("operations");
  const online = useOnline();
  const cache = useQueryClient();
  const queryKey = [
    "operations",
    "company-lms-activation",
    actor,
    organisationId,
  ];
  const status = useQuery({
    queryKey,
    queryFn: async () => {
      const { data, error } = await db().rpc("company_lms_activation", {
        p_organisation_id: organisationId,
      });
      if (error) throw error;
      return companyLmsActivationSchema.parse(data);
    },
  });
  const update = useMutation({
    mutationFn: async (change: {
      field: "activation" | "delegation";
      enabled: boolean;
      version: number;
    }) => {
      requireOnline();
      const { data, error } = await db().rpc("set_company_lms_activation", {
        p_organisation_id: organisationId,
        p_field: change.field,
        p_enabled: change.enabled,
        p_expected_version: change.version,
      });
      if (error) throw error;
      return companyLmsActivationSchema.parse(data);
    },
    onSuccess: async (state) => {
      cache.setQueryData(queryKey, state);
      // Re-read workspace access, retained-data views and the entitlement version.
      await cache.invalidateQueries();
    },
    onError: () => {
      void status.refetch();
    },
  });
  if (status.isError)
    return isDatabasePermissionDenied(status.error) ? null : (
      <ErrorState retry={() => void status.refetch()} />
    );
  const state = status.data;
  if (!state) return null;
  const disabled = !online || status.isFetching || update.isPending;
  return (
    <section className="card section-stack">
      <h3>{t("lmsActivationTitle", { name })}</h3>
      <p>{t("lmsActivationStandard")}</p>
      {state.can_delegate && (
        <label className="checkbox-row">
          <input
            type="checkbox"
            checked={state.delegated}
            disabled={disabled}
            onChange={(event) =>
              update.mutate({
                field: "delegation",
                enabled: event.target.checked,
                version: state.version,
              })
            }
          />
          {t("lmsActivationDelegate")}
        </label>
      )}
      {state.entitled ? (
        <div>
          <p>{t(state.active ? "lmsActivationOn" : "lmsActivationOff")}</p>
          {(state.can_delegate || state.delegated) && (
            <Button
              type="button"
              variant="secondary"
              disabled={disabled}
              onClick={() =>
                update.mutate({
                  field: "activation",
                  enabled: !state.active,
                  version: state.version,
                })
              }
            >
              {t(state.active ? "lmsActivationPause" : "lmsActivationStart")}
            </Button>
          )}
        </div>
      ) : (
        <p className="muted">{t("lmsActivationNoEntitlement")}</p>
      )}
      {update.isError && (
        <Notice kind="error">{t("lmsActivationError")}</Notice>
      )}
    </section>
  );
}
