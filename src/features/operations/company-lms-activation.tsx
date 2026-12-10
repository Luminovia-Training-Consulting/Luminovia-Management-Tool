/** Show the effective company LMS state separately from its commercial entitlement. */
import { useId, type ReactNode } from "react";
import { Link } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { companyLmsActivationSchema } from "./company-premium-schema";
import { ErrorState, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import { portalInternalEdition } from "../../lib/installation-brand";
import { db } from "../../lib/supabase";
import { useOnline, requireOnline } from "../../lib/online";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import "./i18n";
import "./company-lms.css";

/** Join licence and operating controls without changing the existing server roles. */
export function CompanyLmsActivation({
  actor,
  organisationId,
  name,
  entitlement,
  tools,
  statusOnly = false,
}: {
  actor: string;
  organisationId: string;
  name: string;
  entitlement?: ReactNode;
  tools?: { participants: boolean };
  statusOnly?: boolean;
}) {
  const { t } = useTranslation("operations");
  const heading = useId();
  const online = useOnline();
  const lmsAvailability = useInternalLmsAvailability();
  const lmsAvailable = !portalInternalEdition || lmsAvailability === true;
  const cache = useQueryClient();
  const queryKey = [
    "operations",
    "company-lms-activation",
    actor,
    organisationId,
  ];
  const status = useQuery({
    queryKey,
    enabled: online && lmsAvailable,
    refetchOnMount: "always",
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
  if (!lmsAvailable) return null;
  const state = status.data;
  const denied = status.isError && isDatabasePermissionDenied(status.error);
  if (denied && !entitlement) return null;
  const mode = !state?.entitled
    ? "standard"
    : state.active
      ? "active"
      : "paused";
  const statusLabel = {
    standard: t("lmsStatusStandard"),
    active: t("lmsStatusActive"),
    paused: t("lmsStatusPaused"),
  }[mode];
  const disabled = !online || status.isFetching || update.isPending;
  const company = encodeURIComponent(organisationId);

  if (statusOnly) {
    if (!online || status.isPending || status.isError || !state) return null;
    return (
      <p className="company-lms-status-line">
        <span className="badge company-lms-status" data-state={mode}>
          {statusLabel}
        </span>
        <span>
          {t(mode === "paused" ? "lmsActivationOff" : "lmsActivationStandard")}
        </span>
      </p>
    );
  }

  return (
    <section className="company-lms-settings" aria-labelledby={heading}>
      <div className="company-lms-status-line">
        <h3 id={heading}>{t("lmsActivationTitle", { name })}</h3>
        {online && state && !status.isError && (
          <span
            className="badge company-lms-status"
            data-state={mode}
            role="status"
          >
            {statusLabel}
          </span>
        )}
      </div>
      {entitlement}
      {!online ? (
        <Notice>{t("lmsActivationOffline")}</Notice>
      ) : status.isPending ? (
        <Loading />
      ) : status.isError ? (
        !denied && <ErrorState retry={() => void status.refetch()} />
      ) : (
        state && (
          <>
            <p>{t("lmsActivationStandard")}</p>
            <p className="muted">
              {t(
                mode === "active"
                  ? "lmsActivationOn"
                  : mode === "paused"
                    ? "lmsActivationOff"
                    : "lmsActivationNoEntitlement",
              )}
            </p>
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
            {state.entitled && (state.can_delegate || state.delegated) && (
              <div>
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
                  {t(
                    state.active ? "lmsActivationPause" : "lmsActivationStart",
                  )}
                </Button>
              </div>
            )}
          </>
        )
      )}
      {tools && (
        <div
          className="company-lms-links"
          role="group"
          aria-label={t("lmsCompanyTools")}
        >
          <Button asChild variant="secondary">
            <Link to={`/lms?view=classes&company=${company}`}>
              {t("lmsClassesLink")}
            </Link>
          </Button>
          {tools.participants && (
            <Button asChild variant="secondary">
              <Link to={`/lms?view=participants&company=${company}`}>
                {t("lmsParticipantsLink")}
              </Link>
            </Button>
          )}
        </div>
      )}
      {update.isError && (
        <Notice kind="error">{t("lmsActivationError")}</Notice>
      )}
    </section>
  );
}
