/** Compact navigation across administration subpages and existing workflow links. */
import {
  Link,
  matchRoutes,
  Navigate,
  Outlet,
  useLocation,
  useOutletContext,
  useSearchParams,
} from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { SectionLink } from "../../components/section-card";
import { ArrowRight, LayoutDashboard } from "lucide-react";
import { ErrorState, Loading, PageHeading } from "../../components/common";
import { PageNotFound } from "../../components/page-not-found";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { portalInternalEdition } from "../../lib/installation-brand";
import {
  administrationAreas,
  administrationLinks,
  isAssignmentRequest,
  type AdministrationArea,
} from "./navigation-links";
import { useAuth } from "../auth/auth-context";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import "../deletions/i18n";
import {
  permissionsQuery,
  profileQuery,
  userRolesQuery,
} from "../../lib/queries";
import "./navigation.css";

type AdministrationContext = {
  links: ReturnType<typeof administrationLinks>;
  pending: boolean;
  failed: boolean;
  retry: () => void;
};

/** Preserve exact file links and private bookmark state when opening the promoted files area. */
export function LegacyAdministrationFiles() {
  const { search, hash, state } = useLocation();
  return (
    <Navigate
      to={{ pathname: administrationAreas.files.to, search, hash }}
      replace
      state={state}
    />
  );
}

export function AdminNavigation() {
  const { t } = useTranslation();
  const actor = useAuth().session!.user.id;
  const permissions = useQuery(permissionsQuery(actor));
  const roles = useQuery(userRolesQuery(actor));
  const profile = useQuery(profileQuery(actor));
  const lmsAvailable = useInternalLmsAvailability();
  const { pathname } = useLocation();
  const [params] = useSearchParams();
  const failed = permissions.isError || roles.isError || profile.isError;
  const links = administrationLinks(
    roles.data,
    permissions.data,
    profile.data?.active === true && !failed,
    !portalInternalEdition || lmsAvailable === true,
  );
  // Match the same decoded URL and path variants as the router that mounts the page.
  const matches = (path: string) => Boolean(matchRoutes([{ path }], pathname));
  const current = links.find(({ to, end }) => matches(end ? to : `${to}/*`));
  const inAdministration = matches("/admin/*");
  const overview = matches("/admin");
  const legacyDestination = matches("/reset")
    ? "/admin/reset"
    : matches("/clients")
      ? "/admin/clients"
      : matches("/admin/platform/files")
        ? administrationAreas.files.to
        : undefined;
  const controlCenter = matches("/control-center");
  const isChanges = matches("/changes") || matches("/changes/:id");
  const context: AdministrationContext = {
    links,
    pending: permissions.isPending || roles.isPending || profile.isPending,
    failed,
    retry: () => {
      void permissions.refetch();
      void roles.refetch();
      void profile.refetch();
    },
  };
  const legacyAssignment = overview && isAssignmentRequest(params);
  const areaLinks = Object.entries(administrationAreas).filter(([area]) =>
    links.some((entry) => entry.area === area),
  );

  // Mount administrative routes only for the capabilities used to advertise
  // them. Shared routes outside /admin still have their own audience rules.
  if (inAdministration || legacyDestination || controlCenter || isChanges) {
    if (
      [permissions.error, roles.error, profile.error].some(
        isDatabasePermissionDenied,
      )
    )
      return isChanges ? <Navigate to="/" replace /> : <PageNotFound />;
    if (failed) return <ErrorState retry={context.retry} />;
    if (context.pending) return <Loading />;
    const allowed = overview
      ? legacyAssignment
        ? links.some(({ to }) => to === "/admin/assignments")
        : areaLinks.length > 0
      : legacyDestination
        ? links.some(({ to }) => to === legacyDestination)
        : current ||
          areaLinks.some(([, { to }]) => matches(to)) ||
          (matches("/admin/people") &&
            links.some(({ to }) => to === "/people"));
    if (!allowed)
      return isChanges ? <Navigate to="/" replace /> : <PageNotFound />;
  }

  const showSectionNavigation =
    links.length > 0 &&
    (inAdministration || current) &&
    (!overview || legacyAssignment);

  return (
    <>
      {showSectionNavigation && (
        <nav
          className="section-navigation admin-section-navigation"
          aria-label={t("admin")}
        >
          <SectionLink
            to="/admin"
            className="tone-card"
            data-tone="blue"
            title={t("adminOverview")}
            description={t("adminOverviewDescription")}
          />
          {areaLinks.map(([area, { to, label, description }]) => (
            <SectionLink
              key={to}
              to={to}
              className="tone-card"
              data-tone={administrationAreas[area as AdministrationArea].tone}
              title={t(label)}
              description={t(description)}
              aria-current={
                matches(to)
                  ? "page"
                  : current?.area === area ||
                      (legacyAssignment && area === "operations")
                    ? "location"
                    : undefined
              }
            />
          ))}
        </nav>
      )}
      <Outlet context={context} />
    </>
  );
}

/** The overview lists only available areas, and area pages list just their own destinations. */
export function AdministrationSection({ area }: { area?: AdministrationArea }) {
  const { t } = useTranslation();
  const { links, pending, failed, retry } =
    useOutletContext<AdministrationContext>();
  if (failed) return <ErrorState retry={retry} />;
  if (pending) return <Loading />;
  const items = area
    ? links.filter((item) => item.area === area)
    : Object.entries(administrationAreas)
        .filter(([key]) => links.some((item) => item.area === key))
        .map(([, item]) => item);
  const danger = items.filter(
    (item) => "placement" in item && item.placement === "danger",
  );
  const destinations = items.filter((item) => !danger.includes(item));
  const title = area ? t(administrationAreas[area].label) : t("admin");
  const description = area
    ? t(administrationAreas[area].description)
    : undefined;
  if (!items.length) return <PageNotFound />;

  /** Render the same destination controls in normal and restricted sections. */
  function destinationList(
    label: string,
    entries: ReadonlyArray<(typeof items)[number]>,
  ) {
    return (
      <nav aria-label={label}>
        <ul className="administration-destinations">
          {entries.map((item) => {
            const tone = "tone" in item ? item.tone : undefined;
            return (
              <li key={item.to}>
                <Link
                  to={item.to}
                  className={
                    tone ? "navigation-tile tone-card" : "navigation-tile"
                  }
                  data-tone={tone}
                >
                  <span>
                    <strong className="administration-destination-label">
                      {item.to === "/control-center" && (
                        <LayoutDashboard size={20} aria-hidden="true" />
                      )}
                      {t(item.label)}
                    </strong>{" "}
                    <small>{t(item.description)}</small>
                  </span>
                  <ArrowRight size={18} aria-hidden="true" />
                </Link>
              </li>
            );
          })}
        </ul>
      </nav>
    );
  }

  return (
    <>
      <PageHeading
        title={title}
        description={description}
        tone={area && administrationAreas[area].tone}
      />
      {destinations.length > 0 && destinationList(title, destinations)}
      {danger.length > 0 && (
        <section
          className="mt-8 admin-danger-zone"
          aria-labelledby="admin-danger-heading"
        >
          <h2 id="admin-danger-heading">{t("adminDangerZone")}</h2>
          {destinationList(t("adminDangerZone"), danger)}
        </section>
      )}
    </>
  );
}
