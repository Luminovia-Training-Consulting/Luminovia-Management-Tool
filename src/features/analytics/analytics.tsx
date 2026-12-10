import {
  financeRoots,
  type FinanceScope,
  type FinanceWorkspaceOutlet,
} from "../../app/finance-access";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  Link,
  useLocation,
  useOutletContext,
  useSearchParams,
} from "react-router-dom";
import { hashKey, useQuery } from "@tanstack/react-query";
import { currencyCodes } from "../../lib/currencies";
import { DateTime } from "luxon";
import { useTranslation } from "react-i18next";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { Button } from "../../components/ui/button";
import { ResultFilter } from "../../components/result-filter";
import { portalInternalEdition } from "../../lib/installation-brand";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import RevenueForecast from "./revenue-forecast";
import { analyticsAccessQuery, analyticsReportQuery } from "./api";
import {
  analyticsPreset,
  type AnalyticsPreset,
  analyticsUntil,
  reportDateLabel,
  type AnalyticsPeriod,
} from "./period";
import { ReportPanels } from "./report-panels";
import { PersonalIncomeScenario } from "./personal-income-scenario";
import { FinanceReportExport } from "./finance-report-export";
import { financeReportSelectionSchema } from "./finance-report-selection";
import {
  analyticsScopes,
  type AnalyticsAccess,
  type AnalyticsCurrency,
} from "./schema";
import { PeriodForm, ReportingPeriodSelect } from "./report-ui";
import "./i18n";
import "./lecturer-finance-i18n";

const LecturerFinance = lazy(() => import("./lecturer-finance"));
const staffAnalyticsPath = `${financeRoots.staff}/analytics`;
const lecturerFinancePath = `${staffAnalyticsPath}?view=lecturer`;

function AnalyticsView({
  actor,
  access,
  fixedScope,
  exportBoundary,
}: {
  actor: string;
  access: AnalyticsAccess;
  fixedScope?: FinanceScope;
  exportBoundary?: string | null;
}) {
  const { t, i18n } = useTranslation("analytics");
  const [searchParams, setSearchParams] = useSearchParams();
  const { state } = useLocation();
  const outlet = useOutletContext<FinanceWorkspaceOutlet | null>();
  const exportsOnly = exportBoundary !== undefined;
  const saved = financeReportSelectionSchema.safeParse(state?.financeAnalytics);
  const initial =
    exportsOnly &&
    saved.success &&
    saved.data.actor === actor &&
    saved.data.scope === fixedScope
      ? saved.data
      : undefined;
  const requestedScope = searchParams.get("scope");
  const [companyId, setCompanyId] = useState(
    initial?.scope === "company" ? (initial.organisation ?? "") : "",
  );
  const [staffCompanyId, setStaffCompanyId] = useState(
    initial?.scope === "staff" ? (initial.organisation ?? "") : "",
  );
  const [companySearch, setCompanySearch] = useState("");
  const [dateFormVersion, resetDateForm] = useState(0);
  const [preset, setPreset] = useState<AnalyticsPreset>("around");
  const [customPeriod, setCustomPeriod] = useState<AnalyticsPeriod | null>(
    initial?.period ?? null,
  );
  const [choosingCustomDates, setChoosingCustomDates] = useState(
    Boolean(initial),
  );
  const [currency, setCurrency] = useState<AnalyticsCurrency>("EUR");
  const companies = access.organisations.filter((item) => item.company);
  const scopes = analyticsScopes.filter(
    (scope) =>
      (!fixedScope || fixedScope === scope) &&
      (scope === "company" ? companies.length > 0 : access[scope]),
  );
  const defaultScope = scopes.includes("staff") ? "staff" : scopes[0];
  const scope = scopes.find((item) => item === requestedScope) ?? defaultScope;
  const company = companyId
    ? companies.find(({ id }) => id === companyId)
    : companies[0];
  const staffCompany = access.organisations.find(
    ({ id }) => id === staffCompanyId,
  );
  const companyNeedle = companySearch.trim().toLocaleLowerCase();
  const staffOptions = access.organisations.filter(
    ({ id, name }) =>
      id === staffCompany?.id ||
      name.toLocaleLowerCase().includes(companyNeedle),
  );
  const zone =
    (scope === "company" ? company?.time_zone : access.time_zone) ?? "UTC";
  const now = DateTime.now().setZone(zone);
  const period = customPeriod ?? analyticsPreset(preset, now);
  const organisation =
    scope === "company"
      ? company?.id
      : scope === "staff"
        ? staffCompany?.id
        : null;
  const unavailableCompany =
    (scope === "company" && Boolean(companyId) && !company) ||
    (scope === "staff" && Boolean(staffCompanyId) && !staffCompany);
  const reportQuery = analyticsReportQuery(
    actor,
    scope ?? "personal",
    organisation ?? null,
    period,
  );
  const query = useQuery({
    ...reportQuery,
    enabled:
      !exportsOnly &&
      !unavailableCompany &&
      Boolean(scope && analyticsUntil(period)),
  });
  if (!scope) return <p className="panel">{t("unavailable")}</p>;
  const reportScope = unavailableCompany
    ? t("financeJsonCompanyUnavailable")
    : scope === "company"
      ? (company?.name ?? t("company"))
      : scope === "staff"
        ? (staffCompany?.name ?? t("allOrganisations"))
        : t("personal");
  const reportSelection = {
    actor,
    scope,
    organisation: organisation ?? null,
    period,
  };
  const selectedCurrency = query.data?.months.some(
    (month) => month.currencies[currency],
  )
    ? currency
    : (currencyCodes.find((code) =>
        query.data?.months.some((month) => month.currencies[code]),
      ) ?? currency);

  function resetFilters() {
    setCompanyId("");
    setStaffCompanyId("");
    setCompanySearch("");
    setPreset("around");
    setCustomPeriod(null);
    setChoosingCustomDates(false);
    setCurrency("EUR");
    resetDateForm((version) => version + 1);
  }

  const filters = (
    <div className="result-tools">
      <p className="result-filter-context">
        <strong>{reportScope}</strong>
        {` · ${reportDateLabel(period, i18n.language)}`}
      </p>
      <ResultFilter
        label={t("reportFilters")}
        activeCount={
          Number(scope === "staff" && Boolean(staffCompany)) +
          Number(Boolean(customPeriod) || preset !== "around")
        }
      >
        <div className="analytics-filters">
          {scopes.length > 1 && (
            <Field id="analytics-scope" label={t("scope")}>
              <select
                value={scope}
                onChange={(event) => {
                  setPreset("around");
                  setCustomPeriod(null);
                  setChoosingCustomDates(false);
                  resetDateForm((version) => version + 1);
                  setSearchParams(
                    (previous) => {
                      const next = new URLSearchParams(previous);
                      next.set("scope", event.target.value);
                      return next;
                    },
                    { replace: true },
                  );
                }}
              >
                {scopes.map((item) => (
                  <option key={item} value={item}>
                    {t(item)}
                  </option>
                ))}
              </select>
            </Field>
          )}
          {scope === "company" && (
            <Field id="analytics-company" label={t("organisation")}>
              <select
                value={company?.id ?? companyId}
                onChange={(event) => setCompanyId(event.target.value)}
              >
                {unavailableCompany && (
                  <option value={companyId} disabled>
                    {t("financeJsonCompanyUnavailable")}
                  </option>
                )}
                {companies.map(({ id, name }) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
              </select>
            </Field>
          )}
          {scope === "staff" && access.organisations.length > 8 && (
            <Field id="analytics-company-search" label={t("companySearch")}>
              <input
                type="search"
                value={companySearch}
                maxLength={120}
                onChange={(event) => setCompanySearch(event.target.value)}
              />
            </Field>
          )}
          {scope === "staff" && access.organisations.length > 0 && (
            <Field id="analytics-staff-company" label={t("organisation")}>
              <select
                value={staffCompanyId}
                onChange={(event) => setStaffCompanyId(event.target.value)}
              >
                <option value="">{t("allOrganisations")}</option>
                {unavailableCompany && (
                  <option value={staffCompanyId} disabled>
                    {t("financeJsonCompanyUnavailable")}
                  </option>
                )}
                {staffOptions.length === 0 && (
                  <option disabled>{t("noCompanyMatches")}</option>
                )}
                {staffOptions.map(({ id, name }) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
              </select>
            </Field>
          )}
          <ReportingPeriodSelect
            value={choosingCustomDates ? "custom" : preset}
            staff={scope === "staff"}
            onChange={(value) => {
              setChoosingCustomDates(value === "custom");
              // Custom dates only affect the report after explicit validation.
              if (value === "custom") return;
              setPreset(value);
              setCustomPeriod(null);
            }}
          />
        </div>
        {choosingCustomDates && (
          <PeriodForm
            key={`${period.from}/${period.through}/${dateFormVersion}`}
            period={period}
            onApply={setCustomPeriod}
          />
        )}
        <div className="analytics-filter-footer">
          <p className="analytics-muted">{t("timeZone", { zone })}</p>
          <Button type="button" variant="ghost" onClick={resetFilters}>
            {t("resetFilters")}
          </Button>
        </div>
      </ResultFilter>
    </div>
  );
  if (unavailableCompany)
    return (
      <>
        {filters}
        <Notice kind="error">{t("financeJsonCompanyUnavailable")}</Notice>
      </>
    );
  if (exportsOnly)
    return (
      <>
        {filters}
        <FinanceReportExport
          key={hashKey([...reportQuery.queryKey, exportBoundary])}
          selection={reportSelection}
          boundary={exportBoundary}
        />
      </>
    );
  return (
    <>
      {filters}
      {query.isSuccess && outlet?.financeExports && (
        <div>
          <Button asChild variant="secondary">
            <Link
              to={{
                pathname: financeRoots[scope] + "/exports",
                hash: "#finance-analytics-export",
              }}
              state={{ financeAnalytics: reportSelection }}
            >
              {t("financeJsonOpen")}
            </Link>
          </Button>
        </div>
      )}
      {query.isPending && <Loading />}
      {query.isError && <ErrorState retry={() => void query.refetch()} />}
      {query.isSuccess &&
        scope === "staff" &&
        query.data.can_model_pipeline &&
        !organisation && (
          <RevenueForecast
            key={`forecast-${dateFormVersion}`}
            actor={actor}
            zone={query.data.time_zone}
            preferredCurrency={selectedCurrency}
          />
        )}
      {query.isSuccess && (
        <ReportPanels
          key={dateFormVersion}
          personal={scope === "personal"}
          scenario={
            scope === "personal" && (
              <PersonalIncomeScenario
                report={query.data}
                period={period}
                currency={selectedCurrency}
              />
            )
          }
          report={query.data}
          staff={scope === "staff"}
          companyFiltered={scope === "staff" && Boolean(organisation)}
          currency={selectedCurrency}
          setCurrency={setCurrency}
        />
      )}
    </>
  );
}

/** A separate export family, using the same scope and period controls. */
export function FinanceAnalyticsExports({ scope }: { scope: FinanceScope }) {
  const { t } = useTranslation("analytics");
  const { t: lecturerText } = useTranslation("lecturerFinance");
  const outlet = useOutletContext<FinanceWorkspaceOutlet | null>();
  const { hash } = useLocation();
  const panel = useRef<HTMLElement>(null);
  const { session } = useAuth();
  const actor = session?.user.id ?? "";
  const boundary = sessionCacheBoundary(session?.access_token);
  const online = useOnline();
  const access = useQuery({
    ...analyticsAccessQuery(actor),
    enabled: Boolean(actor && online && portalInternalEdition),
    refetchOnMount: "always",
  });
  const allowed =
    access.isSuccess &&
    access.isFetchedAfterMount &&
    (scope === "company"
      ? access.data.organisations.some(({ company }) => company)
      : access.data[scope]);
  useEffect(() => {
    if (!allowed || !online || hash !== "#finance-analytics-export") return;
    panel.current?.focus({ preventScroll: true });
    panel.current?.scrollIntoView?.({ block: "start" });
  }, [allowed, hash, online]);
  if (!actor || !online || !portalInternalEdition) return null;
  if (access.isError) return <ErrorState retry={() => void access.refetch()} />;
  if (access.isPending || !access.isFetchedAfterMount) return <Loading />;
  if (!allowed) return null;
  return (
    <section
      id="finance-analytics-export"
      ref={panel}
      tabIndex={-1}
      aria-labelledby="finance-analytics-export-title"
      className="panel portal-analytics accounting-export-section"
    >
      <div>
        <h2 id="finance-analytics-export-title">{t("financeJsonTitle")}</h2>
        <p className="analytics-muted">{t("financeJsonDescription")}</p>
      </div>
      {scope === "staff" && outlet?.lecturerFinance && (
        <div>
          <Button asChild variant="secondary">
            <Link to={lecturerFinancePath}>{lecturerText("title")}</Link>
          </Button>
        </div>
      )}
      <AnalyticsView
        key={`${actor}:${boundary}`}
        actor={actor}
        access={access.data}
        fixedScope={scope}
        exportBoundary={boundary}
      />
    </section>
  );
}

function LecturerFinanceView({
  actor,
  boundary,
  allowGross,
}: {
  actor: string;
  boundary: string | null;
  allowGross: boolean;
}) {
  const { t } = useTranslation();
  const online = useOnline();
  const [loaded, setLoaded] = useState(false);
  const onReady = useCallback(() => setLoaded(true), []);

  // Avoid fetching the lazy module offline while preserving filters in a loaded view.
  if (!online && !loaded) return <Notice>{t("offline")}</Notice>;
  return (
    <Suspense fallback={<Loading />}>
      <LecturerFinance
        actor={actor}
        boundary={boundary}
        allowGross={allowGross}
        onReady={onReady}
      />
    </Suspense>
  );
}

export function AnalyticsPage({ scope }: { scope?: FinanceScope } = {}) {
  const { t } = useTranslation();
  const { t: lecturerText } = useTranslation("lecturerFinance");
  const [params] = useSearchParams();
  const outlet = useOutletContext<FinanceWorkspaceOutlet | null>();
  const { session } = useAuth();
  const actor = session?.user.id ?? "";
  const boundary = sessionCacheBoundary(session?.access_token);
  const lecturerRequested =
    scope === "staff" && params.get("view") === "lecturer";
  const lecturerAccess =
    actor && portalInternalEdition && scope === "staff"
      ? outlet?.lecturerFinance
      : null;
  // The lecturer view reads only its own account list and selected report.
  const access = useQuery({
    ...analyticsAccessQuery(actor),
    enabled: Boolean(actor && portalInternalEdition && !lecturerRequested),
  });
  return (
    <div className="portal-analytics">
      <PageHeading
        title={t("analytics")}
        description={t("analytics:description")}
      />
      {lecturerAccess && (
        <nav className="page-actions" aria-label={lecturerText("navigation")}>
          <Button asChild variant={lecturerRequested ? "ghost" : "secondary"}>
            <Link
              to={staffAnalyticsPath}
              aria-current={lecturerRequested ? undefined : "page"}
            >
              {lecturerText("overview")}
            </Link>
          </Button>
          <Button asChild variant={lecturerRequested ? "secondary" : "ghost"}>
            <Link
              to={lecturerFinancePath}
              aria-current={lecturerRequested ? "page" : undefined}
            >
              {lecturerText("title")}
            </Link>
          </Button>
        </nav>
      )}
      {lecturerRequested ? (
        lecturerAccess ? (
          <LecturerFinanceView
            key={`${actor}:${boundary}`}
            actor={actor}
            boundary={boundary}
            allowGross={lecturerAccess.gross}
          />
        ) : (
          <p className="panel">{t("analytics:unavailable")}</p>
        )
      ) : actor && portalInternalEdition ? (
        access.isPending ? (
          <Loading />
        ) : access.isError ? (
          <ErrorState retry={() => void access.refetch()} />
        ) : (
          <AnalyticsView
            key={actor}
            actor={actor}
            access={access.data}
            fixedScope={scope}
          />
        )
      ) : (
        <p className="panel">{t("analytics:unavailable")}</p>
      )}
    </div>
  );
}
