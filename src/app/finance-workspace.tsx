import { useQuery } from "@tanstack/react-query";
import {
  Navigate,
  NavLink,
  Outlet,
  useLocation,
  useSearchParams,
} from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ErrorState, Loading, Notice } from "../components/common";
import { PageNotFound } from "../components/page-not-found";
import { useAuth } from "../features/auth/auth-context";
import { learningAnalyticsAccessQuery } from "../features/analytics/learning-api";
import { useInternalLmsAvailabilityQuery } from "../features/learning/platform-lms-access";
import "../features/analytics/learning-i18n";
import { portalInternalEdition } from "../lib/installation-brand";
import { useOnline } from "../lib/online";
import {
  financeRoots,
  financeWorkspaceAccess,
  type FinanceScope,
  type FinanceWorkspaceOutlet,
} from "./finance-access";
import { permissionsQuery, userRolesQuery } from "../lib/queries";
import { isDatabasePermissionDenied } from "../lib/database-errors";
import "./finance-workspace.css";

const tabs = [
  {
    suffix: "",
    key: "overview",
    label: "financeOverview",
  },
  {
    suffix: "/accounting",
    key: "accounting",
    label: "financeAccounting",
  },
  { suffix: "/incoming", key: "incoming", label: "financeIncomingInvoices" },
  {
    suffix: "/analytics",
    key: "analytics",
    label: "analytics",
  },
  { suffix: "/exports", key: "exports", label: "financeExports" },
] as const;

export function FinanceWorkspace({ scope }: { scope: FinanceScope }) {
  const { t } = useTranslation();
  const { pathname, search, hash } = useLocation();
  const [params] = useSearchParams();
  const actor = useAuth().session!.user.id;
  const roles = useQuery(userRolesQuery(actor));
  const permissions = useQuery(permissionsQuery(actor));
  const online = useOnline();
  const lmsCapability = useInternalLmsAvailabilityQuery();
  const lmsAvailable = !portalInternalEdition || lmsCapability.data === true;
  const access = financeWorkspaceAccess(roles.data, permissions.data);
  const current = {
    ...access[scope],
    learning: lmsAvailable && access[scope].learning,
  };
  const learning = useQuery({
    ...learningAnalyticsAccessQuery(actor),
    enabled:
      portalInternalEdition &&
      online &&
      roles.isSuccess &&
      permissions.isSuccess &&
      current.learning,
  });
  if (
    [roles.failureReason, permissions.failureReason].some(
      isDatabasePermissionDenied,
    )
  )
    return <PageNotFound />;
  if (roles.isPending || permissions.isPending) return <Loading />;
  if (roles.isError || permissions.isError)
    return (
      <ErrorState
        retry={() => {
          void roles.refetch();
          void permissions.refetch();
        }}
      />
    );

  const base = financeRoots[scope];
  const selected = pathname.toLowerCase().replace(/\/+$/, "");
  const suffix = selected.slice(base.length);
  if (scope === "personal") {
    if (
      !suffix &&
      params.has("claim") &&
      !access.personal.overview &&
      !access.staff.overview
    )
      return <Navigate to="/" replace />;
    // Older links had one URL for all three audiences. Retain explicit
    // company/management links and management invoice-series notices.
    const requested = params.get("scope");
    const section =
      suffix === "/analytics/learning"
        ? "learning"
        : tabs.find((tab) => tab.suffix === suffix)?.key;
    const legacyScope =
      suffix.startsWith("/analytics") &&
      section &&
      (requested === "company" || requested === "staff") &&
      access[requested][section]
        ? requested
        : !suffix && params.has("series") && access.staff.overview
          ? "staff"
          : undefined;
    // A staff LMS report grant does not authorize platform finance analytics.
    // Check the requested tab before choosing between organizational scopes.
    const fallback = suffix
      ? section &&
        (["staff", "company"] as const).find((area) => access[area][section])
      : access.staff.overview ||
          access.staff.analytics ||
          access.staff.incoming ||
          access.staff.learning
        ? "staff"
        : access.company.accounting
          ? "company"
          : undefined;
    const destination =
      legacyScope ?? (!access.personal.overview ? fallback : undefined);
    if (destination)
      return (
        <Navigate
          to={{ pathname: financeRoots[destination] + suffix, search, hash }}
          replace
        />
      );
  }
  const visible = tabs.filter(({ key }) => current[key]);
  const isLearning = suffix === "/analytics/learning";
  // A direct analytics link and an LMS-only finance landing both depend on
  // installation availability. Let ordinary finance tabs render independently.
  if (
    portalInternalEdition &&
    lmsCapability.data === undefined &&
    access[scope].learning &&
    (isLearning || (!suffix && !visible.length))
  ) {
    if (!online) return <Notice>{t("offline")}</Notice>;
    return lmsCapability.isError ? (
      <ErrorState retry={() => void lmsCapability.refetch()} />
    ) : (
      <Loading />
    );
  }
  if (scope !== "personal" && !visible.length && !current.learning)
    return <PageNotFound />;
  if (
    !(isLearning
      ? current.learning
      : visible.some((tab) => tab.suffix === suffix))
  ) {
    if (scope === "staff" && suffix) return <PageNotFound />;
    const next =
      visible[0]?.suffix ??
      (current.learning && !isLearning ? "/analytics/learning" : null);
    return (
      <Navigate
        to={next === null ? "/" : { pathname: base + next, search, hash }}
        replace
      />
    );
  }
  const canSeeLearning =
    current.learning &&
    ((scope === "staff" && !current.analytics) ||
      (online &&
        learning.isSuccess &&
        (scope === "company"
          ? learning.data.organisations.some(({ company }) => company)
          : learning.data[scope])));
  const platformFinancePath = access.staff.overview
    ? financeRoots.staff
    : access.staff.analytics
      ? financeRoots.staff + "/analytics"
      : access.staff.incoming
        ? financeRoots.staff + "/incoming"
        : undefined;
  const learningOnlyPath =
    lmsAvailable &&
    access.staff.learning &&
    learning.isSuccess &&
    learning.data.staff
      ? financeRoots.staff + "/analytics/learning"
      : undefined;
  const staffPath = platformFinancePath ?? learningOnlyPath;
  return (
    <>
      {scope !== "company" && access.personal.overview && staffPath && (
        <nav className="finance-scope-nav" aria-label={t("financeScope")}>
          <NavLink to={financeRoots.personal}>
            {t("financePersonalFees")}
          </NavLink>
          <NavLink to={staffPath}>
            {t(
              platformFinancePath
                ? "platformFinance"
                : "financePlatformLearning",
            )}
          </NavLink>
        </nav>
      )}
      {visible.length > 0 && (
        <nav
          className="finance-section-nav"
          aria-label={t(
            scope === "staff"
              ? "platformFinance"
              : scope === "company"
                ? "companyFinance"
                : "myFinance",
          )}
        >
          {visible.map(({ suffix: path, label }) => (
            <NavLink key={path} to={base + path} end>
              {t(label)}
            </NavLink>
          ))}
          {canSeeLearning && (
            <NavLink to={base + "/analytics/learning"} end>
              {t("learningAnalytics:title")}
            </NavLink>
          )}
        </nav>
      )}
      <Outlet
        context={
          {
            financeExports: current.exports,
            lecturerFinance:
              scope === "staff" &&
              portalInternalEdition &&
              access.staff.lecturerFinance
                ? {
                    gross:
                      permissions.data?.includes("finance.gross.read") ?? false,
                  }
                : null,
          } satisfies FinanceWorkspaceOutlet
        }
      />
    </>
  );
}

export function LegacyFinanceRoute({ to }: { to: string }) {
  const { search, hash } = useLocation();
  return <Navigate to={{ pathname: to, search, hash }} replace />;
}
