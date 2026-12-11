/** Only the licensed course profile is entered from a dedicated academy build. */
import {
  Link,
  Navigate,
  Outlet,
  Route,
  Routes,
  useLocation,
  useMatch,
  useOutletContext,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { lazy, Suspense, useContext } from "react";
import { useTranslation } from "react-i18next";
import { SkipToContent } from "../components/skip-to-content";
import { PageNotFound } from "../components/page-not-found";
import { ErrorState, Loading, Notice } from "../components/common";
import { Preferences } from "../components/preferences";
import { Button } from "../components/ui/button";
import { academyAdministrationQuery } from "../features/accounts/academy-api";
import { AcademySupportAccessPage } from "../features/accounts/academy-support";
import {
  AcademyAppearancePreferences,
  AcademyPersonalSettingsPage,
} from "../features/accounts/academy-personal-settings";
import { useAuth } from "../features/auth/auth-context";
import { SwaggerRoute } from "../features/developer-api/swagger-route";
import { AuthCallback } from "../features/auth/callback";
import { AcademyCourseAccess } from "../features/auth/installation-access";
import { Login } from "../features/auth/login";
import { PasswordRecovery } from "../features/auth/password";
import { SignOutButton } from "../features/auth/sign-out-button";
import { ClearCourseDraftContext } from "../features/learning/course-draft-context";
import { CourseDraftSession } from "../features/learning/course-draft-session";
import { NotificationsMenu } from "../features/notifications/notifications-menu";
import { AcademyBrandLinksFooter } from "../features/branding/academy-brand-links-panel";
import { AcademyBrandImage } from "../features/branding/academy-logo-image";
import { AcademyBrandProvider } from "../features/branding/academy-brand-provider";
import { useAcademyBrand } from "../features/branding/academy-branding";
import { useOnline } from "../lib/online";
import { isConfigured } from "../lib/supabase";
import {
  hasLearningAnalytics,
  learningAnalyticsAccessQuery,
} from "../features/analytics/learning-api";
import "../features/analytics/learning-i18n";
import "../features/learning/academy-timetable-i18n";
import "./academy-routes.css";
import { academySignInDestination } from "./sign-in-destination";

// Public sign-in and the learning entry do not need the administration or help screens.
const HelpCenter = lazy(() =>
  import("../features/help/help").then((module) => ({
    default: module.HelpCenter,
  })),
);
const ApiToolsPage = lazy(() =>
  import("../features/developer-api/api-navigation").then((module) => ({
    default: module.ApiToolsPage,
  })),
);
const AcademyAdministrationPage = lazy(() =>
  import("../features/learning/academy-administration").then((module) => ({
    default: module.AcademyAdministrationPage,
  })),
);
const AcademyTimetable = lazy(() =>
  import("../features/learning/academy-timetable").then((module) => ({
    default: module.AcademyTimetable,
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
const LearningHubPage = lazy(() =>
  import("../features/learning/course-hub").then(({ LearningHubPage }) => ({
    default: LearningHubPage,
  })),
);
const CourseWorkspacePage = lazy(() =>
  import("../features/learning/learning").then((module) => ({
    default: module.CourseWorkspacePage,
  })),
);

const StandaloneSwagger = lazy(() =>
  import("../features/developer-api/standalone-swagger").then((module) => ({
    default: module.StandaloneSwagger,
  })),
);

const courseId =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

const AcademyAuditPage = lazy(() =>
  import("../features/audit/audit").then((module) => ({
    default: module.AcademyAuditPage,
  })),
);
const NotificationsPage = lazy(() =>
  import("../features/notifications/notifications").then((module) => ({
    default: module.NotificationsPage,
  })),
);
const AcademyApiExplorer = lazy(() =>
  import("../features/developer-api/academy-explorer").then((module) => ({
    default: module.AcademyApiExplorer,
  })),
);
const LearningAnalyticsPage = lazy(() =>
  import("../features/analytics/learning").then((module) => ({
    default: module.LearningAnalyticsPage,
  })),
);
const AdminMailPage = lazy(() =>
  import("../features/admin/mail").then((module) => ({
    default: module.AdminMailPage,
  })),
);
function AcademyLogin() {
  const { session } = useAuth();
  const location = useLocation();
  const returnTo = academySignInDestination(location.state?.returnTo);
  if (session) return <Navigate to={returnTo ?? "/"} replace />;
  return (
    <div className="login-page">
      <div className="login-preferences">
        <Preferences />
      </div>
      <Login footer={<AcademyBrandLinksFooter />} />
    </div>
  );
}

/** Session recovery remains a native Auth flow even when the course profile is closed. */
function AcademySession() {
  const { session, loading, error } = useAuth();
  const location = useLocation();
  if (loading) return <Loading />;
  if (error) return <ErrorState />;
  if (!isConfigured || !session) {
    const returnTo = academySignInDestination(
      location.pathname + location.search + location.hash,
    );
    return (
      <Navigate to="/login" replace state={returnTo ? { returnTo } : null} />
    );
  }
  return <Outlet key={session.user.id} />;
}

function AcademyCourseProfile() {
  const workspace = useMatch("/courses/:id/workspace");
  const learning = useMatch("/learning");
  const [params] = useSearchParams();
  const creator = learning ? params.get("creator") : null;
  const { session } = useAuth();
  if (!session) return null;
  const actor = session.user.id;
  return (
    <CourseDraftSession
      scope={`${actor}:${workspace?.params.id ?? ""}:${creator ?? ""}`}
    >
      <AcademyCourseProfileGate actor={actor} />
    </CourseDraftSession>
  );
}

function AcademyCourseProfileGate({ actor }: { actor: string }) {
  const swagger = useMatch("/api/swagger");
  const clearDraft = useContext(ClearCourseDraftContext);
  const { pathname, search, hash } = useLocation();
  const returnTo = academySignInDestination(pathname + search + hash);
  return (
    <AcademyCourseAccess
      actor={actor}
      stayAfterSetup={Boolean(returnTo)}
      onWriteAccessLost={clearDraft ?? undefined}
    >
      {(access) =>
        swagger ? (
          <Outlet context={access} />
        ) : (
          <AcademyWorkspaceFrame key={actor} actor={actor} access={access} />
        )
      }
    </AcademyCourseAccess>
  );
}

/** Keep the offline shell available while the private log requires a live connection. */
function AcademyAuditRoute() {
  const online = useOnline();
  const { t } = useTranslation();
  return online ? <AcademyAuditPage /> : <Notice>{t("offline")}</Notice>;
}

function AcademyWorkspaceFrame({
  actor,
  access,
}: {
  actor: string;
  access: "active" | "grace";
}) {
  const brand = useAcademyBrand();
  const online = useOnline();
  const { t, i18n } = useTranslation();
  const administration = useQuery({
    ...academyAdministrationQuery(actor),
    enabled: online,
    refetchInterval: (query) => (online && query.state.data ? 15_000 : false),
  });
  const learningAnalytics = useQuery({
    ...learningAnalyticsAccessQuery(actor),
    enabled: online,
  });
  const authority =
    online && administration.isFetchedAfterMount && administration.isSuccess
      ? administration.data
      : null;
  return (
    <>
      <SkipToContent targetId="academy-main" />
      <header className="academy-header">
        <Link to="/learning" className="academy-brand">
          <AcademyBrandImage fallback={brand.mark} alt="" />
          <span>{brand.name}</span>
        </Link>
        <div className="academy-header-actions">
          <AcademyTimetableLink />
          {online &&
            learningAnalytics.isSuccess &&
            hasLearningAnalytics(learningAnalytics.data) && (
              <Button variant="secondary" asChild>
                <Link to="/analytics/learning">
                  {t("learningAnalytics:title")}
                </Link>
              </Button>
            )}
          {authority && (
            <Button variant="secondary" asChild>
              <Link to="/administration">{t("academyAdministration")}</Link>
            </Button>
          )}
          <NotificationsMenu
            id={actor}
            zone={Intl.DateTimeFormat().resolvedOptions().timeZone}
            academy={access}
          />
          <Button asChild variant="secondary">
            <Link to="/settings">{t("academySettings")}</Link>
          </Button>
          <AcademyAppearancePreferences actor={actor} access={access} />
          <SignOutButton variant="secondary" />
        </div>
      </header>
      <main id="academy-main" className="academy-main" tabIndex={-1}>
        {access === "grace" && (
          <Notice>
            {i18n.language.startsWith("de")
              ? "Während der Lizenz-Kulanzfrist ist der Kursbereich schreibgeschützt."
              : "Course workspaces are read-only during the licence grace period."}
          </Notice>
        )}
        <Suspense fallback={<Loading />}>
          <Outlet context={access} />
        </Suspense>
      </main>
    </>
  );
}

function AcademyTimetableLink() {
  const { t } = useTranslation("academyTimetable");
  return (
    <Button variant="secondary" asChild>
      <Link to="/timetable">{t("title")}</Link>
    </Button>
  );
}

function AcademyWorkspace() {
  const { id = "" } = useParams();
  const access = useOutletContext<"active" | "grace">();
  if (!courseId.test(id)) return <PageNotFound />;
  return <CourseWorkspacePage key={id} academy={access} />;
}

function AcademyCourseHub() {
  const access = useOutletContext<"active" | "grace">();
  return <LearningHubPage academy={access} />;
}

function AcademyInbox() {
  const access = useOutletContext<"active" | "grace">();
  return <NotificationsPage academy={access} />;
}

function AcademyMailSettings() {
  const access = useOutletContext<"active" | "grace">();
  return <AdminMailPage academy={access} />;
}

function AcademyTimetableRoute() {
  const { session } = useAuth();
  return session && <AcademyTimetable actor={session.user.id} />;
}

export default function AcademyRoutes() {
  const signingIn = useMatch("/login");
  const swagger = useMatch("/api/swagger");
  return (
    <AcademyBrandProvider>
      <Routes>
        <Route path="/login" element={<AcademyLogin />} />
        <Route path="/help" element={<HelpCenter />} />
        <Route path="/lti/authorize" element={<LtiAuthorize />} />
        <Route path="/lti/selection" element={<LtiDeepLinkReview />} />
        <Route path="/auth/callback" element={<AuthCallback />} />
        <Route element={<AcademySession />}>
          <Route
            path="/auth/password"
            element={
              <div className="academy-main">
                <PasswordRecovery />
              </div>
            }
          />
          <Route
            path="/support/access"
            element={<AcademySupportAccessPage />}
          />
          <Route element={<AcademyCourseProfile />}>
            <Route index element={<Navigate to="/learning" replace />} />
            <Route path="/learning" element={<AcademyCourseHub />} />
            <Route
              path="/administration"
              element={<AcademyAdministrationPage />}
            />
            <Route
              path="/administration/audit"
              element={<AcademyAuditRoute />}
            />
            <Route
              path="/administration/mail"
              element={<AcademyMailSettings />}
            />
            <Route path="/notifications" element={<AcademyInbox />} />
            <Route path="/timetable" element={<AcademyTimetableRoute />} />
            <Route
              path="/analytics/learning"
              element={<LearningAnalyticsPage />}
            />
            <Route path="/settings" element={<AcademyPersonalSettingsPage />} />
            <Route path="/api" element={<ApiToolsPage />} />
            <Route
              path="/api/docs"
              element={
                <SwaggerRoute>
                  <AcademyApiExplorer />
                </SwaggerRoute>
              }
            />
            <Route
              path="/api/swagger"
              element={
                <SwaggerRoute>
                  <StandaloneSwagger />
                </SwaggerRoute>
              }
            />
            <Route
              path="/courses"
              element={<Navigate to="/learning" replace />}
            />
            <Route
              path="/courses/:id/workspace"
              element={<AcademyWorkspace />}
            />
          </Route>
        </Route>
        <Route path="*" element={<PageNotFound standalone />} />
      </Routes>
      {!signingIn && !swagger && <AcademyBrandLinksFooter />}
    </AcademyBrandProvider>
  );
}
