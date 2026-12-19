/**
 * Routes for the internal operations portal. Public Auth and help routes
 * stay outside the protected user-keyed subtree.
 */
import { lazy, type ReactElement } from "react";
import { useQuery } from "@tanstack/react-query";
import { FinanceWorkspace, LegacyFinanceRoute } from "./finance-workspace";
import {
  CommunicationForum,
  CommunicationWorkspace,
  LegacyForumRoute,
  LegacyWikiRoute,
  SectionHub,
} from "./section-hubs";
import {
  Navigate,
  Outlet,
  Route,
  Routes,
  useLocation,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { useAuth } from "../features/auth/auth-context";
import { SwaggerRoute } from "../features/developer-api/swagger-route";
import { PortalAccess } from "../features/auth/portal-access";
import { AuthCallback } from "../features/auth/callback";
import { Login } from "../features/auth/login";
import { PasswordRecovery } from "../features/auth/password";
import {
  AdminNavigation,
  AdministrationSection,
  LegacyAdministrationFiles,
} from "../features/admin/navigation";
import { isAssignmentRequest } from "../features/admin/navigation-links";
import { Preferences } from "../components/preferences";
import { ErrorState, Loading, Notice } from "../components/common";
import { useOnline } from "../lib/online";
import { useTranslation } from "react-i18next";
import { PageNotFound } from "../components/page-not-found";
import { isConfigured } from "../lib/supabase";
import { permissionsQuery, userRolesQuery } from "../lib/queries";
import { hasTeachingRole } from "../features/auth/internal-capabilities";
import { InternalLmsRoute } from "../features/learning/internal-lms-route";
import { canOpenPortalMaterials } from "../features/learning/portal-audience";
import { isDatabasePermissionDenied } from "../lib/database-errors";
import { portalSignInDestination } from "./sign-in-destination";
import { AcademyBrandProvider } from "../features/branding/academy-brand-provider";
const DeletionsPage = lazy(() =>
  import("../features/deletions/deletions").then((module) => ({
    default: module.DeletionsPage,
  })),
);
const PlatformBrandingPage = lazy(() =>
  import("../features/admin/platform-branding").then((module) => ({
    default: module.PlatformBrandingPage,
  })),
);

// Public login and help do not need the private workspace runtime.
const Shell = lazy(() =>
  import("./shell").then((module) => ({ default: module.Shell })),
);
const Dashboard = lazy(() =>
  import("../features/dashboard/dashboard").then((module) => ({
    default: module.Dashboard,
  })),
);
const ChangeRequestsPage = lazy(() =>
  import("../features/changes/changes").then((module) => ({
    default: module.ChangeRequestsPage,
  })),
);
const JobDetail = lazy(() =>
  import("../features/jobs/jobs").then((module) => ({
    default: module.JobDetail,
  })),
);
const ProfilePage = lazy(() =>
  import("../features/profile/profile").then((module) => ({
    default: module.ProfilePage,
  })),
);
const FilesPage = lazy(() =>
  import("../features/files/files").then((module) => ({
    default: module.FilesPage,
  })),
);

const JobDiscovery = lazy(() =>
  import("../features/jobs/discovery").then((module) => ({
    default: module.JobDiscovery,
  })),
);

const StandaloneSwagger = lazy(() =>
  import("../features/developer-api/standalone-swagger").then((module) => ({
    default: module.StandaloneSwagger,
  })),
);

const PortalLms = lazy(() =>
  import("../features/learning/portal-lms").then((module) => ({
    default: module.PortalLms,
  })),
);
const AnnouncementsPage = lazy(() =>
  import("../features/announcements/announcements").then((module) => ({
    default: module.AnnouncementsPage,
  })),
);
const NotificationsPage = lazy(() =>
  import("../features/notifications/notifications").then((module) => ({
    default: module.NotificationsPage,
  })),
);
const SettingsPage = lazy(() =>
  import("../features/notifications/notifications").then((module) => ({
    default: module.SettingsPage,
  })),
);

const AdminAuditPage = lazy(() =>
  import("../features/audit/audit").then((module) => ({
    default: module.AdminAuditPage,
  })),
);
const AdminAnnouncementsPage = lazy(() =>
  import("../features/announcements/admin").then((module) => ({
    default: module.AdminAnnouncementsPage,
  })),
);
const WhiteLabelSetupPage = lazy(() =>
  import("../features/admin/white-label-setup").then((module) => ({
    default: module.WhiteLabelSetupPage,
  })),
);
// Storage-only installations have no legacy schema replay or reset socket.
// AdminNavigation denies reset links. Old status links return to administration.
const ResetUnavailable = () => <Navigate to="/admin" replace />;
const PlatformResetPage = import.meta.env.PORTAL_STORAGE_ONLY
  ? ResetUnavailable
  : lazy(() =>
      import("../features/admin/platform-reset").then((module) => ({
        default: module.PlatformResetPage,
      })),
    );
const PlatformResetStatus = import.meta.env.PORTAL_STORAGE_ONLY
  ? ResetUnavailable
  : lazy(() =>
      import("../features/admin/platform-reset").then((module) => ({
        default: module.PlatformResetStatus,
      })),
    );
const AssignmentCustomerSettingsPage = lazy(() =>
  import("../features/admin/assignment-customer-settings").then((module) => ({
    default: module.AssignmentCustomerSettingsPage,
  })),
);
const CompanyInvoiceReviewPage = lazy(() =>
  import("../features/accounting/company-invoice-intake").then((module) => ({
    default: module.CompanyInvoiceReviewPage,
  })),
);
const PlatformLmsSettingsPage = lazy(() =>
  import("../features/admin/platform-lms-settings").then((module) => ({
    default: module.PlatformLmsSettings,
  })),
);
const AdminMailPage = lazy(() =>
  import("../features/admin/mail").then((module) => ({
    default: module.AdminMailPage,
  })),
);
const PlatformJsonPage = lazy(() =>
  import("../features/platform-json/platform-json-page").then(
    ({ PlatformJsonPage }) => ({
      default: PlatformJsonPage,
    }),
  ),
);
const ApiExplorer = lazy(() =>
  import("../features/developer-api/portal-explorer").then((module) => ({
    default: module.ApiExplorer,
  })),
);
const HelpCenter = lazy(() =>
  import("../features/help/help").then((module) => ({
    default: module.HelpCenter,
  })),
);

const TaxonomyPage = lazy(() =>
  import("../features/taxonomy/taxonomy").then((module) => ({
    default: module.TaxonomyPage,
  })),
);

const AccountsPage = lazy(() =>
  import("../features/accounts/accounts").then((module) => ({
    default: module.AccountsPage,
  })),
);

const PeopleDirectory = lazy(() =>
  import("../features/people/people").then((module) => ({
    default: module.PeopleDirectory,
  })),
);

const PersonProfile = lazy(() =>
  import("../features/people/people").then((module) => ({
    default: module.PersonProfile,
  })),
);

const ContractsPage = lazy(() =>
  import("../features/commercial/contracts").then((module) => ({
    default: module.ContractsPage,
  })),
);

const FinancePage = lazy(() =>
  import("../features/commercial/finance").then((module) => ({
    default: module.FinancePage,
  })),
);

const AnalyticsPage = lazy(() =>
  import("../features/analytics/analytics").then((module) => ({
    default: module.AnalyticsPage,
  })),
);

const LearningAnalyticsPage = lazy(() =>
  import("../features/analytics/learning").then((module) => ({
    default: module.LearningAnalyticsPage,
  })),
);

const AccountingPage = lazy(() =>
  import("../features/accounting/accounting").then((module) => ({
    default: module.AccountingPage,
  })),
);

const ClientsPage = lazy(() =>
  import("../features/operations/clients").then((module) => ({
    default: module.ClientsPage,
  })),
);

const CourseReadinessPage = lazy(() =>
  import("../features/readiness/readiness").then((module) => ({
    default: module.CourseReadinessPage,
  })),
);

const SupportDeskPage = lazy(() =>
  import("../features/support/support").then((module) => ({
    default: module.SupportDeskPage,
  })),
);
const EnquiriesPage = lazy(() =>
  import("../features/enquiries/enquiries").then((module) => ({
    default: module.EnquiriesPage,
  })),
);
const LearningHubPage = lazy(() =>
  import("../features/learning/course-hub").then((module) => ({
    default: module.LearningHubPage,
  })),
);

const ControlCenterPage = lazy(() =>
  import("../features/workbench/control-center").then((module) => ({
    default: module.ControlCenterPage,
  })),
);
const CourseCloseoutFollowupPage = lazy(() =>
  import("../features/learning/course-closeout-followup").then((module) => ({
    default: module.CourseCloseoutFollowupRoute,
  })),
);

const LtiAuthorize = lazy(() =>
  import("../features/learning/lti-course").then((module) => ({
    default: module.LtiAuthorize,
  })),
);
const LtiDeepLinkReview = lazy(() =>
  import("../features/learning/lti-course").then((module) => ({
    default: module.LtiDeepLinkReview,
  })),
);
const CourseWorkspacePage = lazy(() =>
  import("../features/learning/learning").then((module) => ({
    default: module.CourseWorkspacePage,
  })),
);

const PortalSearch = lazy(() =>
  import("../features/search/search").then((module) => ({
    default: module.PortalSearch,
  })),
);

const ChatPage = lazy(() =>
  import("../features/chat/chat").then((module) => ({
    default: module.ChatPage,
  })),
);

const CalendarPage = lazy(() =>
  import("../features/calendar/calendar").then((module) => ({
    default: module.CalendarPage,
  })),
);

const AdminPage = lazy(() =>
  import("../features/admin/admin").then((module) => ({
    default: module.AdminPage,
  })),
);

/** Wait for session resolution before entering private routes; remount local state when the actor changes. */
function Protected() {
  const { session, loading, error } = useAuth();
  const location = useLocation();
  if (loading) return <Loading />;
  if (error) return <ErrorState />;
  const returnTo = portalSignInDestination(
    location.pathname + location.search + location.hash,
  );
  if (!isConfigured || !session)
    return (
      <Navigate to="/login" replace state={returnTo ? { returnTo } : null} />
    );
  // Auth clears remote queries separately. Remount private local state too
  // when a different account signs in through another tab/native Auth event.
  return (
    <PortalAccess key={session.user.id} stayAfterSetup={Boolean(returnTo)}>
      <Outlet />
    </PortalAccess>
  );
}

function PortalLogin() {
  const { state } = useLocation();
  const returnTo = portalSignInDestination(state?.returnTo);
  return (
    <div className="login-page">
      <div className="login-preferences">
        <Preferences />
      </div>
      <Login returnPath={returnTo ?? "/"} />
    </div>
  );
}

/** Gate route branches before any of their feature pages (or loaders) mount. */
function PortalAudience({ area }: { area: "enquiries" | "learning" }) {
  const actor = useAuth().session!.user.id;
  const [params] = useSearchParams();
  const programmeView =
    area === "learning" && params.get("view") === "programmes";
  const materialView =
    area === "learning" && params.get("view") === "materials";
  const roles = useQuery(userRolesQuery(actor));
  const permissions = useQuery({
    ...permissionsQuery(actor),
    enabled: area === "enquiries" || programmeView || materialView,
  });
  if (isDatabasePermissionDenied(roles.error)) return <PageNotFound />;
  if (roles.isError) return <ErrorState retry={() => void roles.refetch()} />;
  if (roles.isPending) return <Loading />;

  const administrator = roles.data.includes("admin");
  if (area === "learning") {
    if (roles.data.includes("participant")) return <Outlet />;
    if (programmeView && roles.data.includes("client")) return <Outlet />;
    if (materialView && canOpenPortalMaterials(roles.data, undefined))
      return <Outlet />;
    // Older teaching links used the learner entry point for the course list.
    if (!params.has("view") && hasTeachingRole(roles.data))
      return <Navigate to="/courses" replace />;
    if (
      (!programmeView && !materialView) ||
      isDatabasePermissionDenied(permissions.error)
    )
      return <PageNotFound />;
    if (permissions.isError)
      return <ErrorState retry={() => void permissions.refetch()} />;
    if (permissions.isPending) return <Loading />;
    return (
      materialView
        ? canOpenPortalMaterials(roles.data, permissions.data)
        : permissions.data.includes("courses.manage")
    ) ? (
      <Outlet />
    ) : (
      <PageNotFound />
    );
  }

  if (administrator) return <Outlet />;
  if (
    !roles.data.includes("management") ||
    isDatabasePermissionDenied(permissions.error)
  )
    return <PageNotFound />;
  if (permissions.isError)
    return <ErrorState retry={() => void permissions.refetch()} />;
  if (permissions.isPending) return <Loading />;
  return permissions.data.includes("organisations.manage") ? (
    <Outlet />
  ) : (
    <PageNotFound />
  );
}

function LmsOnly() {
  return (
    <InternalLmsRoute>
      <Outlet />
    </InternalLmsRoute>
  );
}

export default function PortalRoutes() {
  return (
    <AcademyBrandProvider>
      <Routes>
        <Route path="/help" element={<HelpCenter />} />
        <Route path="/login" element={<PortalLogin />} />
        <Route path="/lti/authorize" element={<LtiAuthorize />} />
        <Route path="/lti/selection" element={<LtiDeepLinkReview />} />
        <Route path="/auth/callback" element={<AuthCallback />} />
        <Route path="/reset-status" element={<PlatformResetStatus />} />
        <Route element={<Protected />}>
          <Route
            path="/api/swagger"
            element={
              <SwaggerRoute>
                <StandaloneSwagger />
              </SwaggerRoute>
            }
          />
          <Route path="welcome" element={<Navigate to="/" replace />} />
          <Route element={<Shell />}>
            <Route index element={<Dashboard />} />
            <Route path="jobs" element={<JobDiscovery />} />
            <Route path="jobs/:id" element={<JobDetailRoute />} />
            <Route path="calendar" element={<CalendarPage />} />
            <Route path="chats" element={<CommunicationWorkspace />}>
              <Route index element={<ChatPage />} />
              <Route path="forum" element={<CommunicationForum />} />
            </Route>
            <Route path="search" element={<PortalSearch />} />
            <Route path="client" element={<Navigate to="/" replace />} />
            <Route element={<LmsOnly />}>
              <Route path="lms" element={<PortalLms />} />
              <Route
                path="my-reviews"
                element={<PortalLms legacy="reviews" />}
              />
              <Route
                path="delivery"
                element={<PortalLms legacy="classLog" />}
              />
              <Route
                path="courses/:id/workspace"
                element={<CourseWorkspacePage />}
              />
            </Route>
            <Route path="courses" element={<SectionHub kind="courses" />} />
            <Route
              path="readiness"
              element={
                <SectionHub kind="courses" current="readiness">
                  <CourseReadinessPage />
                </SectionHub>
              }
            />
            <Route
              path="readiness/:id"
              element={
                <SectionHub kind="courses" current="readiness">
                  <CourseReadinessPage />
                </SectionHub>
              }
            />
            <Route
              path="support"
              element={
                <SectionHub kind="assistance" current="support">
                  <SupportDeskPage />
                </SectionHub>
              }
            />
            <Route
              path="support/:id"
              element={
                <SectionHub kind="assistance" current="support">
                  <SupportDeskPage />
                </SectionHub>
              }
            />
            <Route
              path="replacements"
              element={<Navigate to="/jobs" replace />}
            />
            <Route element={<PortalAudience area="learning" />}>
              <Route element={<LmsOnly />}>
                <Route path="learning" element={<LearningHubPage />} />
              </Route>
            </Route>
            <Route
              path="timesheets"
              element={<Navigate to="/finance" replace />}
            />
            <Route
              path="finance"
              element={<FinanceWorkspace scope="personal" />}
            >
              <Route index element={<FinancePage />} />
              <Route
                path="accounting"
                element={<AccountingPage key="personal" scope="personal" />}
              />
              <Route
                path="exports"
                element={
                  <AccountingPage
                    key="personal-exports"
                    scope="personal"
                    exportsOnly
                  />
                }
              />
              <Route
                path="analytics"
                element={<AnalyticsPage key="personal" scope="personal" />}
              />
              <Route element={<LmsOnly />}>
                <Route
                  path="analytics/learning"
                  element={
                    <LearningAnalyticsPage key="personal" scope="personal" />
                  }
                />
              </Route>
            </Route>
            <Route
              path="client/finance"
              element={<FinanceWorkspace scope="company" />}
            >
              <Route
                path="accounting"
                element={<AccountingPage key="company" scope="company" />}
              />
              <Route
                path="exports"
                element={
                  <AccountingPage
                    key="company-exports"
                    scope="company"
                    exportsOnly
                  />
                }
              />
              <Route
                path="analytics"
                element={<AnalyticsPage key="company" scope="company" />}
              />
              <Route element={<LmsOnly />}>
                <Route
                  path="analytics/learning"
                  element={
                    <LearningAnalyticsPage key="company" scope="company" />
                  }
                />
              </Route>
            </Route>
            <Route
              path="analytics"
              element={<LegacyFinanceRoute to="/finance/analytics" />}
            />
            <Route
              path="analytics/learning"
              element={<LegacyFinanceRoute to="/finance/analytics/learning" />}
            />
            <Route
              path="accounting"
              element={<LegacyFinanceRoute to="/finance/accounting" />}
            />
            <Route path="wiki" element={<LegacyWikiRoute />} />
            <Route
              path="assistance"
              element={<SectionHub kind="assistance" />}
            />
            <Route
              path="api"
              element={<SectionHub kind="assistance" current="api" />}
            />
            <Route path="forum" element={<LegacyForumRoute />} />
            <Route path="files" element={<FilesPage />} />
            <Route path="profile" element={<ProfilePage />} />
            <Route
              path="profile/contracts"
              element={<ContractsPage key="personal" scope="personal" />}
            />
            <Route path="notifications" element={<NotificationsPage />} />
            <Route path="announcements" element={<AnnouncementsPage />} />
            <Route path="settings" element={<SettingsPage />} />
            <Route
              path="api/docs"
              element={
                <SwaggerRoute>
                  <ApiExplorer />
                </SwaggerRoute>
              }
            />
            <Route
              path="availability"
              element={<Navigate to="/calendar" replace />}
            />
            <Route
              path="security"
              element={<Navigate to="/settings" replace />}
            />
            <Route path="auth/password" element={<PasswordRecovery />} />
            <Route element={<AdminNavigation />}>
              <Route path="clients" element={<ClientsPage />} />
              <Route
                path="reset"
                element={<Navigate to="/admin/reset" replace />}
              />
              <Route path="people" element={<PeopleDirectory />} />
              <Route path="people/:id" element={<PersonProfile />} />
              <Route
                path="control-center"
                element={
                  <OnlineOnly>
                    <ControlCenterPage />
                  </OnlineOnly>
                }
              />
              <Route path="topics" element={<TaxonomyPage />} />
              <Route path="contracts" element={<LegacyContractsRoute />} />
              <Route element={<PortalAudience area="enquiries" />}>
                <Route path="enquiries" element={<EnquiriesPage />} />
                <Route path="enquiries/:id" element={<EnquiriesPage />} />
              </Route>
              <Route
                path="workbench"
                element={
                  <OnlineOnly>
                    <CourseCloseoutFollowupPage />
                  </OnlineOnly>
                }
              />
              <Route path="changes" element={<ChangeRequestsPage />} />
              <Route path="changes/:id" element={<ChangeRequestsPage />} />
              <Route path="admin">
                <Route index element={<AdministrationIndex />} />
                <Route
                  path="operations"
                  element={<AdministrationSection area="operations" />}
                />
                <Route
                  path="directory"
                  element={<AdministrationSection area="directory" />}
                />
                <Route
                  path="platform"
                  element={<AdministrationSection area="platform" />}
                />
                <Route
                  path="platform/json"
                  element={
                    <OnlineOnly>
                      <PlatformJsonPage />
                    </OnlineOnly>
                  }
                />
                <Route
                  path="platform/branding"
                  element={
                    <OnlineOnly>
                      <PlatformBrandingPage />
                    </OnlineOnly>
                  }
                />
                <Route
                  path="platform/lms"
                  element={
                    <OnlineOnly>
                      <PlatformLmsSettingsPage />
                    </OnlineOnly>
                  }
                />
                <Route
                  path="platform/support"
                  element={<SupportDeskPage staff />}
                />
                <Route
                  path="platform/support/:id"
                  element={<SupportDeskPage staff />}
                />
                <Route
                  path="files"
                  element={<FilesPage entry="operations" />}
                />
                <Route
                  path="platform/files"
                  element={<LegacyAdministrationFiles />}
                />
                <Route
                  path="finance"
                  element={<FinanceWorkspace scope="staff" />}
                >
                  <Route
                    index
                    element={<FinancePage key="staff" scope="staff" />}
                  />
                  <Route
                    path="accounting"
                    element={<AccountingPage key="staff" scope="staff" />}
                  />
                  <Route
                    path="incoming"
                    element={
                      <OnlineOnly>
                        <CompanyInvoiceReviewPage />
                      </OnlineOnly>
                    }
                  />
                  <Route
                    path="exports"
                    element={
                      <AccountingPage
                        key="staff-exports"
                        scope="staff"
                        exportsOnly
                      />
                    }
                  />
                  <Route
                    path="analytics"
                    element={<AnalyticsPage key="staff" scope="staff" />}
                  />
                  <Route element={<LmsOnly />}>
                    <Route
                      path="analytics/learning"
                      element={
                        <LearningAnalyticsPage key="staff" scope="staff" />
                      }
                    />
                  </Route>
                </Route>
                <Route path="assignments" element={<AdminPage />} />
                <Route path="people" element={<LegacyLecturersRoute />} />
                <Route path="clients" element={<ClientsPage />} />
                <Route path="accounts" element={<AccountsPage />} />
                <Route
                  path="contracts"
                  element={<ContractsPage key="staff" scope="staff" />}
                />
                <Route
                  path="mail"
                  element={
                    <OnlineOnly>
                      <AdminMailPage />
                    </OnlineOnly>
                  }
                />
                <Route
                  path="assignment-customer"
                  element={<AssignmentCustomerSettingsPage />}
                />
                <Route path="white-label" element={<WhiteLabelSetupPage />} />
                <Route path="reset" element={<PlatformResetPage />} />
                <Route path="deletions" element={<DeletionsPage />} />
                <Route
                  path="audit"
                  element={
                    <OnlineOnly>
                      <AdminAuditPage />
                    </OnlineOnly>
                  }
                />
                <Route
                  path="announcements"
                  element={<AdminAnnouncementsPage />}
                />
              </Route>
            </Route>
          </Route>
        </Route>
        <Route path="*" element={<PageNotFound standalone />} />
      </Routes>
    </AcademyBrandProvider>
  );
}

/** Preserve saved links and notifications from before the contracts split. */
function LegacyContractsRoute() {
  const { session } = useAuth();
  const permissions = useQuery(permissionsQuery(session!.user.id));
  const { search, hash } = useLocation();
  if (permissions.isPending) return <Loading />;
  if (permissions.isError)
    return <ErrorState retry={() => void permissions.refetch()} />;
  const manager = permissions.data.includes("contracts.manage");
  const params = new URLSearchParams(search);
  if (!manager) params.delete("user");
  return (
    <Navigate
      replace
      to={{
        pathname: manager ? "/admin/contracts" : "/profile/contracts",
        search: params.toString(),
        hash,
      }}
    />
  );
}

function OnlineOnly({ children }: { children: ReactElement }) {
  const online = useOnline();
  const { t } = useTranslation();
  return online ? children : <Notice>{t("offline")}</Notice>;
}

/** Keep bookmarks for the former separate expertise directory working. */
function LegacyLecturersRoute() {
  const [params] = useSearchParams();
  const id = params.get("user");
  return (
    <Navigate
      replace
      to={
        id && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(id)
          ? `/people/${id}?expertise=1`
          : "/people"
      }
    />
  );
}

/** Preserve assignment links published before the administration overview. */
function AdministrationIndex() {
  const [params] = useSearchParams();
  return isAssignmentRequest(params) ? (
    <AdminPage />
  ) : (
    <AdministrationSection />
  );
}

/** Discard detail drafts and retry identities when navigation selects a different job ID. */
function JobDetailRoute() {
  const { id } = useParams();
  return <JobDetail key={id} />;
}
