import { hasTeachingRole } from "../auth/internal-capabilities";
/** Lists current courses using only the signed-in actor's live access projection. */
import { PublishedExamResults } from "./timed-exam";
import {
  useContext,
  lazy,
  Suspense,
  useMemo,
  useState,
  type CSSProperties,
} from "react";
import { Link, useSearchParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ArrowLeft,
  ArrowRight,
  BookOpen,
  CalendarDays,
  Clock,
  MessageCircle,
} from "lucide-react";
import { Button } from "../../components/ui/button";
import {
  ErrorState,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { PageNotFound } from "../../components/page-not-found";
import { useInternalLmsAvailability } from "./platform-lms-access";
import { dateTime } from "../../lib/dates";
import { useDeadlineClock } from "../../lib/deadline-clock";
import { useOnline } from "../../lib/online";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { useAuth } from "../auth/auth-context";
import { academyPremiumContext } from "../auth/academy-lms-package";
import { AcademyCompanyLecturerBlocks } from "../operations/company-lecturer-blocks";
import { courseHubQuery, type CourseOverview } from "./api";
import {
  coursePhaseTone,
  coursePhaseWindow,
  coursePhases,
  type CoursePhase,
  type CoursePhaseSelection,
} from "./course-phase";
import { CoursePhaseFilter } from "./course-phase-filter";
import { CompanyInvitations } from "./company-invitations";
import { AcademyCourseDraft } from "./academy-draft";
import { LearningPrograms } from "./learning-programs";
import "./i18n";
import "../../components/course-card.css";
import { courseCardAccents } from "../../components/course-card-accent";
import "./learning.css";

const AcademyCourseArchive = lazy(() =>
  import("./academy-course-archive").then(({ AcademyCourseArchive }) => ({
    default: AcademyCourseArchive,
  })),
);

const MaterialLibrary = lazy(() =>
  import("./material-library").then(({ MaterialLibrary }) => ({
    default: MaterialLibrary,
  })),
);

const PersonalPortfolio = lazy(() =>
  import("./portfolio").then((module) => ({
    default: module.PersonalPortfolio,
  })),
);

/** Open the authorised workspace from a card with its actual teaching phase. */
function CourseCard({
  course,
  phase,
  accentStyle,
}: {
  course: CourseOverview;
  phase: CoursePhase;
  accentStyle: CSSProperties | undefined;
}) {
  const { t, i18n } = useTranslation("learning");
  const start = course.next_start_at ?? course.starts_at;
  const workspace = `/courses/${course.id}/workspace`;
  return (
    <article
      className="panel learning-card course-card-surface"
      style={accentStyle}
      data-tone={coursePhaseTone[phase]}
    >
      <header className="learning-course-card-header">
        <div className="course-card-label">
          <BookOpen size={18} aria-hidden="true" />
          {course.organisation_name && <span>{course.organisation_name}</span>}
        </div>
        <span className="badge course-state-chip">
          {t(`phaseLabel.${phase}`)}
        </span>
      </header>
      <h3>
        <Link to={workspace}>{course.title}</Link>
      </h3>
      <div className="course-card-facts">
        <span>
          <CalendarDays size={16} aria-hidden="true" />
          {start
            ? dateTime(start, i18n.language, course.time_zone)
            : t("unscheduled")}
        </span>
        <span>
          <Clock size={16} aria-hidden="true" />
          {course.time_zone}
        </span>
      </div>
      <div className="course-card-actions">
        <Button asChild>
          <Link to={workspace}>
            {t("openWorkspace")} <ArrowRight size={16} aria-hidden="true" />
          </Link>
        </Button>
        {course.lms_enabled ? (
          <Button asChild variant="secondary">
            <Link to={workspace + "#course-chat"}>
              <MessageCircle size={16} aria-hidden="true" /> {t("courseChat")}
            </Link>
          </Button>
        ) : (
          <span className="badge">{t("premiumOffCourseBadge")}</span>
        )}
      </div>
    </article>
  );
}

/** Refresh the authorised list on navigation and reconnect before displaying any cached courses. */
export function LearningHubPage({ academy }: { academy?: "active" | "grace" }) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const lmsAvailable = useInternalLmsAvailability() !== false;
  if (!academy && !lmsAvailable) return <PageNotFound />;
  return (
    <>
      <PageHeading
        title={t("hub")}
        description={t("hubHelp")}
        action={
          <Button asChild variant="secondary">
            <Link
              to={
                academy
                  ? "/help?topic=academy-classes"
                  : "/help?topic=lms-learning"
              }
            >
              {t("helpGuides", { ns: "translation" })}
            </Link>
          </Button>
        }
      />
      {online ? (
        <ConnectedLearningHub academy={academy} />
      ) : (
        <Notice>{t("workspaceOffline")}</Notice>
      )}
    </>
  );
}

function ConnectedLearningHub({ academy }: { academy?: "active" | "grace" }) {
  const actor = useAuth().session!.user.id;
  const { t } = useTranslation("learning");
  const [params] = useSearchParams();
  const materials = params.get("view") === "materials";
  const programmes = params.get("view") === "programmes";
  const roles = useQuery({
    ...userRolesQuery(actor),
    enabled: !academy || materials || programmes,
  });
  const permissions = useQuery({
    ...permissionsQuery(actor),
    enabled: materials || programmes,
  });
  const canBrowseCatalogue =
    hasTeachingRole(roles.data) ||
    permissions.data?.includes("courses.manage") === true;
  const results = params.get("view") === "results";
  const portfolio = params.get("view") === "portfolio";
  const premium = useContext(academyPremiumContext);
  const dashboard = !materials && !results && !programmes && !portfolio;
  const learnerNavigation =
    Boolean(academy) || (roles.isSuccess && roles.data.includes("participant"));
  const [selection, setSelection] = useState<CoursePhaseSelection>("all");
  const query = useQuery({
    ...courseHubQuery(actor),
    // Only the dashboard and material selector consume the scoped course list.
    enabled: dashboard || materials,
    staleTime: 0,
    refetchOnMount: "always",
    refetchInterval: 10_000,
    retry: false,
  });

  const { data: courses, dataUpdatedAt } = query;
  const [phaseClock, setPhaseClock] = useState(Date.now);
  const now = Math.max(phaseClock, dataUpdatedAt);
  const accents = useMemo(
    () => courseCardAccents(query.data ?? []),
    [query.data],
  );
  const { phaseGroups, nextBoundary } = useMemo(() => {
    const phaseGroups: Record<CoursePhase, CourseOverview[]> = {
      current: [],
      upcoming: [],
      completed: [],
      unscheduled: [],
    };
    let nextBoundary = Infinity;
    if (dashboard && courses) {
      for (const course of courses) {
        const courseWindow = coursePhaseWindow(
          course.starts_at,
          course.ends_at,
          now,
        );
        phaseGroups[courseWindow.phase].push(course);
        nextBoundary = Math.min(nextBoundary, courseWindow.nextBoundary);
      }
      // The server returns newest starts first. Upcoming courses are nearest first.
      phaseGroups.upcoming.reverse();
    }
    return { phaseGroups, nextBoundary };
  }, [courses, dashboard, now]);
  useDeadlineClock(query.isSuccess ? nextBoundary : Infinity, setPhaseClock);

  return (
    <div className="course-learning-hub">
      {learnerNavigation ? (
        <nav className="course-learning-nav" aria-label={t("hub")}>
          <Button asChild variant="navigation">
            <Link to="/learning" aria-current={dashboard ? "page" : undefined}>
              {t("hub")}
            </Link>
          </Button>
          <Button asChild variant="navigation">
            <Link
              to="/learning?view=materials"
              aria-current={materials ? "page" : undefined}
            >
              {t("materialLibrary")}
            </Link>
          </Button>
          <Button asChild variant="navigation">
            <Link
              to="/learning?view=programmes"
              aria-current={programmes ? "page" : undefined}
            >
              {t("title", { ns: "learningPrograms" })}
            </Link>
          </Button>
          {premium && (
            <Button asChild variant="navigation">
              <Link
                to="/learning?view=portfolio"
                aria-current={portfolio ? "page" : undefined}
              >
                {t("portfolio")}
              </Link>
            </Button>
          )}
          {premium && (
            <Button asChild variant="navigation">
              <Link
                to="/learning?view=results"
                aria-current={results ? "page" : undefined}
              >
                {t("results", { ns: "timedExam" })}
              </Link>
            </Button>
          )}
        </nav>
      ) : canBrowseCatalogue && (materials || programmes) ? (
        <div className="form-actions">
          <Button asChild variant="secondary">
            <Link to="/courses">
              <ArrowLeft size={16} aria-hidden="true" /> {t("back")}
            </Link>
          </Button>
        </div>
      ) : null}
      {dashboard && academy === "active" && (
        <AcademyCourseDraft actor={actor} />
      )}
      {dashboard && academy && (
        <Suspense fallback={null}>
          <AcademyCourseArchive
            key={actor}
            actor={actor}
            readOnly={academy === "grace"}
          />
        </Suspense>
      )}
      {dashboard && academy && <AcademyCompanyLecturerBlocks actor={actor} />}
      {dashboard && !academy && roles.data?.includes("participant") && (
        <CompanyInvitations actor={actor} />
      )}
      {!premium && (portfolio || results) ? (
        <Notice>{t("premiumOff")}</Notice>
      ) : programmes ? (
        roles.isError || permissions.isError ? (
          <ErrorState
            retry={() =>
              void Promise.all([roles.refetch(), permissions.refetch()])
            }
          />
        ) : roles.isPending || permissions.isPending ? (
          <Loading />
        ) : (
          <LearningPrograms
            actor={actor}
            academy={Boolean(academy)}
            audience={
              permissions.data.includes("courses.manage")
                ? "staff"
                : roles.data.includes("client")
                  ? "company"
                  : "participant"
            }
            allowCourseTemplates={!academy}
          />
        )
      ) : portfolio ? (
        <Suspense fallback={<Loading />}>
          <PersonalPortfolio actor={actor} readOnly={academy === "grace"} />
        </Suspense>
      ) : results ? (
        <PublishedExamResults actor={actor} />
      ) : query.isPending || !query.isFetchedAfterMount ? (
        <Loading />
      ) : query.isError ? (
        <ErrorState retry={() => void query.refetch()} />
      ) : materials ? (
        <Suspense fallback={<Loading />}>
          <MaterialLibrary
            actor={actor}
            courses={query.data}
            readOnly={academy === "grace"}
            academy={academy === "active"}
            canBrowseCatalogue={canBrowseCatalogue}
          />
        </Suspense>
      ) : query.data.length === 0 ? (
        <div className="empty-state">{t("noCourses")}</div>
      ) : (
        <div className="course-hub-groups">
          <section className="panel course-hub-filter">
            <CoursePhaseFilter
              id="learning-course-phase"
              value={selection}
              onChange={setSelection}
            />
          </section>
          {selection !== "all" && phaseGroups[selection].length === 0 && (
            <div className="empty-state">{t("noCoursesInPhase")}</div>
          )}
          {coursePhases
            .filter((group) => selection === "all" || group === selection)
            .map((group) => {
              const courses = phaseGroups[group];
              if (courses.length === 0) return null;
              return (
                <section
                  className="course-hub-group"
                  data-phase={group}
                  aria-labelledby={`course-phase-${group}`}
                  key={group}
                >
                  <h2 id={`course-phase-${group}`}>{t(`phase.${group}`)}</h2>
                  <div className="learning-grid">
                    {courses.map((course) => (
                      <CourseCard
                        key={course.id}
                        course={course}
                        accentStyle={accents.get(course.id)}
                        phase={group}
                      />
                    ))}
                  </div>
                </section>
              );
            })}
        </div>
      )}
    </div>
  );
}
