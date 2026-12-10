/** The CMS LMS opens existing tenant-scoped tools directly and leaves course authority to their APIs. */
import {
  lazy,
  Suspense,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import {
  Armchair,
  ArrowRight,
  ChartColumnIncreasing,
  ListTodo,
  GraduationCap,
  ListChecks,
  NotebookPen,
  Search,
  Star,
  Users,
} from "lucide-react";
import { Link, useNavigate, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { ProgressRing } from "../../components/progress-ring";
import { PageNotFound } from "../../components/page-not-found";
import { Button } from "../../components/ui/button";
import { courseCardAccents } from "../../components/course-card-accent";
import "../../components/course-card.css";
import { useOnline } from "../../lib/online";
import { dateTime } from "../../lib/dates";
import { courseOptionLabel } from "./course-option-label";
import { canRetryNextPage } from "../../lib/paged-read";
import { mergeCursorItems } from "../../lib/cursor-rows";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { useAuth } from "../auth/auth-context";
import {
  courseDirectoryQuery,
  courseWorkspaceNavigationQuery,
  type CourseOverview,
} from "./api";
import type { CourseWorkspaceNavigation } from "./course-workspace-navigation-schema";
import { InternalLmsRoute } from "./internal-lms-route";
import { canOpenPortalMaterials, portalLmsAccess } from "./portal-audience";
import "./portal-lms-i18n";
import "./portal-lms.css";

const LearningAnalytics = lazy(() =>
  import("../analytics/learning").then((module) => ({
    default: module.LearningAnalyticsPage,
  })),
);
const CompanyDirectory = lazy(() =>
  import("../operations/company-lms-directory").then((module) => ({
    default: module.CompanyLmsDirectory,
  })),
);
const Readiness = lazy(() =>
  import("../readiness/readiness").then((module) => ({
    default: module.CourseReadinessPage,
  })),
);
const Delivery = lazy(() =>
  import("../changes/delivery").then((module) => ({
    default: module.DeliveryPage,
  })),
);
const Reviews = lazy(() =>
  import("../people/reviews").then((module) => ({
    default: module.MyCourseReviews,
  })),
);
const Programmes = lazy(() =>
  import("./learning-programs").then((module) => ({
    default: module.LearningPrograms,
  })),
);
const Invitations = lazy(() =>
  import("./company-invitations").then((module) => ({
    default: module.CompanyInvitations,
  })),
);

const lmsSections = [
  ["courses", GraduationCap, "blue"],
  ["classes", Armchair, "mint"],
  ["participants", Users, "coral"],
  ["programmes", ListChecks, "violet"],
  ["analytics", ChartColumnIncreasing, "violet"],
  ["instructorRatings", Star, "violet"],
  ["readiness", ListTodo, "amber"],
  ["classLog", NotebookPen, "mint"],
  ["reviews", Star, "violet"],
] as const;

type LmsSection = (typeof lmsSections)[number][0];
type CourseTool = keyof typeof courseActions;
type Action = { label: string; anchor: string };
const lmsContentId = "portal-lms-current-section";

const courseActions = {
  dates: { label: "openDates", anchor: "course-schedule" },
  attendance: { label: "openAttendance", anchor: "course-register" },
  activities: { label: "openActivities", anchor: "course-learning" },
  assignments: { label: "openAssignments", anchor: "course-submissions" },
  grades: { label: "openWeightedGrades", anchor: "course-weighted-gradebook" },
  classes: { label: "openClass", anchor: "course-classes" },
  participants: { label: "openParticipants", anchor: "course-participants" },
  curriculum: { label: "openCurriculum", anchor: "course-curriculum" },
  exams: { label: "openExams", anchor: "course-exam" },
  materials: { label: "openMaterials", anchor: "course-materials" },
  courseChat: { label: "openCourseChat", anchor: "course-chat" },
} satisfies Record<string, Action>;

/** Derive available actions once the selected course has returned its current audience. */
function actionsFor(
  tool: CourseTool,
  course: CourseWorkspaceNavigation,
): Action[] {
  const { staff, client, learner } = course.access;
  switch (tool) {
    case "attendance":
      if (!course.has_sessions) return [];
      if (course.access.manager || course.access.teacher || client) {
        return [
          courseActions.attendance,
          ...(course.access.manager && course.lms_enabled && course.ended
            ? [{ label: "openCourseCloseout", anchor: "course-closeout" }]
            : []),
        ];
      }
      return learner
        ? [{ ...courseActions.attendance, label: "openOwnAttendance" }]
        : [];
    case "activities":
    case "assignments":
      return course.lms_enabled && (staff || client || learner)
        ? [courseActions[tool]]
        : [];
    case "grades": {
      if (!course.lms_enabled) return [];
      const actions: Action[] = [];
      if (staff || learner) {
        actions.push(courseActions.grades, {
          label: "openQuizGrades",
          anchor: "course-gradebook",
        });
      }
      if (course.ended && (staff || learner || client)) {
        actions.push({
          label: "openEvaluations",
          anchor: "course-evaluations",
        });
      }
      return actions;
    }
    case "classes":
      return staff || client ? [courseActions.classes] : [];
    case "participants": {
      if (client || course.access.manager) {
        return [
          courseActions.participants,
          { label: "enrolParticipants", anchor: "course-enrolments" },
        ];
      }
      return staff && (course.lms_enabled || course.has_sessions)
        ? [courseActions.participants]
        : [];
    }
    case "curriculum":
      return course.lms_enabled && (staff || learner)
        ? [courseActions.curriculum]
        : [];
    case "courseChat":
      return course.lms_enabled ? [courseActions.courseChat] : [];
    case "exams": {
      if (!course.lms_enabled) return [];
      const actions: Action[] = [];
      if (staff || learner || client) {
        actions.push(courseActions.exams);
      }
      if (staff || learner || (client && course.exam_required)) {
        actions.push({
          label: staff && !learner ? "openResults" : "openReleasedResults",
          anchor: "course-exam-results",
        });
      }
      return actions;
    }
    default:
      return [courseActions[tool]];
  }
}

/** Use the same debounced, privacy-scoped search for the directory and tool picker. */
function useCourseSearch() {
  const [search, setSearch] = useState("");
  const [term, setTerm] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setTerm(search.trim()), 250);
    return () => clearTimeout(timer);
  }, [search]);
  return { search, setSearch, term };
}

/** Page through scoped courses. A bookmark resolves independently of the visible catalogue page. */
function CourseToolPicker({
  actor,
  tool,
  library,
}: {
  actor: string;
  tool: CourseTool;
  library: boolean;
}) {
  const { t, i18n } = useTranslation("portalLms");
  const field = useId();
  const [params, setParams] = useSearchParams();
  const picked = params.get("course");
  const { search, setSearch, term } = useCourseSearch();
  function pickCourse(id: string) {
    const next = new URLSearchParams(params);
    if (id) next.set("course", id);
    else next.delete("course");
    setParams(next, { replace: true });
  }
  const catalogue = useInfiniteQuery(courseDirectoryQuery(actor, term));
  const retryNext = canRetryNextPage(catalogue);
  const pending =
    catalogue.isPending ||
    (catalogue.isStale && !catalogue.isFetchedAfterMount);
  const failed = catalogue.isError && !retryNext;
  const pages = pending || failed ? undefined : catalogue.data?.pages;
  const courses = useMemo(() => mergeCursorItems(pages), [pages]);
  const automatic =
    !search.trim() && !term && !catalogue.hasNextPage && courses.length === 1
      ? courses[0]?.id
      : undefined;
  const courseId = picked ?? automatic ?? "";
  const navigation = useQuery({
    ...courseWorkspaceNavigationQuery(actor, courseId, tool === "curriculum"),
    enabled: Boolean(courseId),
  });
  const current =
    navigation.isFetchedAfterMount && navigation.isSuccess
      ? navigation.data
      : undefined;
  const denied = isDatabasePermissionDenied(navigation.error);
  const linkedCourse = current?.course;
  const actions = current ? actionsFor(tool, current) : [];
  const syllabus =
    current && tool === "curriculum" && actions.length === 0
      ? linkedCourse?.syllabus?.trim()
      : undefined;
  const links = syllabus
    ? [{ label: "courseOverview", anchor: "course-overview" }]
    : actions;
  return (
    <section
      className="panel portal-lms-picker"
      aria-labelledby={field + "-title"}
    >
      <h2 id={field + "-title"}>{t(tool)}</h2>
      <p className="muted">{t(`${tool}Description`)}</p>
      <Field id={`${field}-search`} label={t("searchCourses")}>
        <input
          id={`${field}-search`}
          type="search"
          value={search}
          onChange={(event) => setSearch(event.currentTarget.value)}
        />
      </Field>
      {(courses.length > 0 || linkedCourse) && (
        <Field id={field} label={t("course")}>
          <select
            id={field}
            value={denied ? "" : courseId}
            onChange={(event) => pickCourse(event.target.value)}
          >
            <option value="">{t("course")}</option>
            {linkedCourse &&
              !courses.some(({ id }) => id === linkedCourse.id) && (
                <option value={linkedCourse.id}>
                  {courseOptionLabel(linkedCourse, i18n.language)}
                </option>
              )}
            {courses
              .filter(({ id }) => !denied || id !== courseId)
              .map((course) => (
                <option key={course.id} value={course.id}>
                  {courseOptionLabel(course, i18n.language)}
                </option>
              ))}
          </select>
        </Field>
      )}
      {failed ? (
        <ErrorState retry={() => void catalogue.refetch()} />
      ) : pending ? (
        <Loading />
      ) : courses.length === 0 && (term || !linkedCourse) ? (
        <p role="status">{t(term ? "noMatchingCourses" : "empty")}</p>
      ) : null}
      {courseId &&
        (navigation.isError ? (
          denied ? (
            <Notice>{t("courseUnavailable")}</Notice>
          ) : (
            <ErrorState retry={() => void navigation.refetch()} />
          )
        ) : !current ? (
          <Loading />
        ) : links.length === 0 ? (
          <Notice>{t("unavailable")}</Notice>
        ) : (
          <div className="portal-lms-course-selection">
            {linkedCourse && <h3>{linkedCourse.title}</h3>}
            {syllabus && (
              <div className="portal-lms-syllabus">
                <h4>{t("courseSyllabus")}</h4>
                <p>{syllabus}</p>
              </div>
            )}
            <div className="portal-lms-actions">
              {links.map(({ label, anchor }, index) => (
                <Button
                  asChild
                  key={anchor}
                  variant={index === 0 ? "default" : "secondary"}
                >
                  <Link to={`/courses/${courseId}/workspace#${anchor}`}>
                    {t(label)} <ArrowRight size={16} aria-hidden="true" />
                  </Link>
                </Button>
              ))}
            </div>
          </div>
        ))}
      {!pending && !failed && (catalogue.hasNextPage || retryNext) && (
        <Button
          type="button"
          variant="secondary"
          disabled={catalogue.isFetching}
          onClick={() => void catalogue.fetchNextPage({ cancelRefetch: false })}
        >
          {t(
            retryNext
              ? "retryMoreCourses"
              : catalogue.isFetchingNextPage
                ? "loadingMoreCourses"
                : "loadMoreCourses",
          )}
        </Button>
      )}
      {tool === "materials" && library && (
        <Link className="text-link" to="/learning?view=materials">
          {t("library")}
        </Link>
      )}
    </section>
  );
}

/** Report scheduled elapsed sessions explicitly, separate from course readiness. */
function CourseScheduleProgress({
  course,
}: {
  course: Pick<CourseOverview, "session_count" | "elapsed_session_count">;
}) {
  const { t } = useTranslation("portalLms");
  const total = course.session_count;
  const elapsed = course.elapsed_session_count;
  if (!total || elapsed === undefined) return null;
  const description = t("elapsed", { elapsed, total });
  return (
    <div className="portal-lms-schedule">
      <ProgressRing
        value={Math.round((100 * elapsed) / total)}
        label={t("schedule")}
        valueText={description}
      />
      <span>{description}</span>
    </div>
  );
}

/** Show the currently authorised course portfolio without hiding it inside the task picker. */
function CourseDirectory({
  actor,
  planning,
}: {
  actor: string;
  planning?: "manageCourses" | "planCourses";
}) {
  const { t, i18n } = useTranslation("portalLms");
  const field = useId();
  const { search, setSearch, term } = useCourseSearch();
  const [colouredIds, setColouredIds] = useState<Set<string>>(() => new Set());
  const courseList = useRef<HTMLUListElement>(null);
  const pagingFrom = useRef<{ term: string; ids: Set<string> } | null>(null);
  const catalogue = useInfiniteQuery(courseDirectoryQuery(actor, term));
  const retryNext = canRetryNextPage(catalogue);
  // Reuse a still-fresh page on return. Older data waits for the scoped refresh.
  const pending =
    catalogue.isPending ||
    (catalogue.isStale && !catalogue.isFetchedAfterMount);
  const failed = catalogue.isError && !retryNext;
  const pages = catalogue.data?.pages;
  const courses = useMemo(
    () =>
      pending || failed || !pages
        ? []
        : Array.from(
            new Map(
              pages.flatMap(({ items }) =>
                items.map((item) => [item.id, item] as const),
              ),
            ).values(),
          ),
    [failed, pages, pending],
  );
  const instructors = new Intl.ListFormat(i18n.language);
  const uncoloured = courses.filter(({ id }) => !colouredIds.has(id));
  const colourOrder = uncoloured.length
    ? new Set([...colouredIds, ...uncoloured.map(({ id }) => id)])
    : colouredIds;
  if (colourOrder !== colouredIds) setColouredIds(colourOrder);
  const accents = courseCardAccents(Array.from(colourOrder, (id) => ({ id })));
  useEffect(() => {
    const previous = pagingFrom.current;
    if (!previous || catalogue.isFetching) return;
    pagingFrom.current = null;
    if (previous.term !== term || failed) return;
    const firstNew = courses.findIndex(({ id }) => !previous.ids.has(id));
    if (firstNew >= 0)
      courseList.current?.children.item(firstNew)?.querySelector("a")?.focus();
  }, [catalogue.isFetching, courses, failed, term]);
  const fetchNextPage = () => {
    pagingFrom.current = { term, ids: new Set(courses.map(({ id }) => id)) };
    void catalogue.fetchNextPage({ cancelRefetch: false });
  };
  return (
    <section
      className="portal-lms-directory"
      aria-labelledby={field + "-title"}
    >
      <div className="portal-lms-directory-header">
        <h2 id={field + "-title"}>{t("courses")}</h2>
        <div className="portal-lms-directory-tools">
          <label className="portal-lms-search" htmlFor={field}>
            <Search size={18} aria-hidden="true" />
            <span className="sr-only">{t("searchCourses")}</span>
            <input
              id={field}
              type="search"
              placeholder={t("searchCourses")}
              value={search}
              onChange={(event) => setSearch(event.currentTarget.value)}
            />
          </label>
          {planning && (
            <Button asChild variant="secondary">
              <Link to="/courses">{t(planning)}</Link>
            </Button>
          )}
        </div>
      </div>
      {failed ? (
        <ErrorState retry={() => void catalogue.refetch()} />
      ) : pending ? (
        <Loading />
      ) : (
        courses.length === 0 && (
          <p role="status">{t(term ? "noMatchingCourses" : "empty")}</p>
        )
      )}
      <ul className="portal-lms-courses" ref={courseList}>
        {courses.map((course) => (
          <li
            key={course.id}
            className="panel course-card-surface portal-lms-course"
            style={accents.get(course.id)}
          >
            <h3>{course.title}</h3>
            {course.organisation_name && (
              <p className="muted">{course.organisation_name}</p>
            )}
            {course.starts_at && (
              <p className="muted">
                <time dateTime={course.starts_at}>
                  {dateTime(course.starts_at, i18n.language, course.time_zone)}
                </time>
                {course.ends_at && (
                  <>
                    {" "}
                    –{" "}
                    <time dateTime={course.ends_at}>
                      {dateTime(
                        course.ends_at,
                        i18n.language,
                        course.time_zone,
                      )}
                    </time>
                  </>
                )}
              </p>
            )}
            {course.instructor_names !== undefined && (
              <p className="muted">
                {course.instructor_names.length > 0 ? (
                  <>
                    <strong>{t("instructors")}</strong>{" "}
                    {instructors.format(course.instructor_names)}
                  </>
                ) : (
                  t("noInstructor")
                )}
              </p>
            )}
            <CourseScheduleProgress course={course} />
            <Button asChild variant="secondary">
              <Link
                to={`/courses/${course.id}/workspace#course-overview`}
                aria-label={`${t("openCourse")} · ${course.title}`}
              >
                {t("openCourse")} <ArrowRight size={16} aria-hidden="true" />
              </Link>
            </Button>
          </li>
        ))}
      </ul>
      {!pending && !failed && (catalogue.hasNextPage || retryNext) && (
        <Button
          variant="secondary"
          disabled={catalogue.isFetching}
          onClick={fetchNextPage}
        >
          {t(
            retryNext
              ? "retryMoreCourses"
              : catalogue.isFetchingNextPage
                ? "loadingMoreCourses"
                : "loadMoreCourses",
          )}
        </Button>
      )}
    </section>
  );
}

function LmsNavigation({
  active,
  visible,
  company,
}: {
  active: LmsSection | CourseTool;
  visible: LmsSection[];
  company: string | null;
}) {
  const { t } = useTranslation("portalLms");
  const navigate = useNavigate();
  const selectId = useId();
  const requested = useRef<LmsSection | null>(null);
  const [picked, setPicked] = useState<{ from: string; destination: string }>();
  const choices = lmsSections.flatMap(([section, Icon, tone]) => {
    if (!visible.includes(section)) return [];
    const params = new URLSearchParams();
    if (section !== "courses") params.set("view", section);
    if (
      company &&
      (section === "classes" ||
        section === "participants" ||
        section === "instructorRatings")
    )
      params.set("company", company);
    return [
      { section, Icon, tone, path: params.size ? `/lms?${params}` : "/lms" },
    ];
  });
  const current = choices.find(({ section }) => section === active);
  const next =
    picked?.from === active
      ? choices.find(({ section }) => section === picked.destination)
      : undefined;
  useEffect(() => {
    if (requested.current !== active) return;
    requested.current = null;
    document.getElementById(lmsContentId)?.focus();
  }, [active]);
  if (!choices.length) return null;
  return (
    <nav className="portal-lms-navigation" aria-label={t("sections")}>
      <div className="portal-lms-navigation-links">
        {choices.map(({ section, Icon, tone, path }) => (
          <Link
            key={section}
            className="tone-card"
            data-tone={tone}
            to={path}
            aria-current={active === section ? "page" : undefined}
          >
            <Icon size={18} aria-hidden="true" />
            {t(section)}
          </Link>
        ))}
      </div>
      <form
        className="portal-lms-navigation-picker"
        data-tone={current?.tone}
        onSubmit={(event) => {
          event.preventDefault();
          if (!next || next.section === active) return;
          requested.current = next.section;
          setPicked(undefined);
          void navigate(next.path);
        }}
      >
        <Field id={selectId} label={t("section")}>
          <select
            value={next?.section ?? current?.section ?? ""}
            onChange={(event) =>
              setPicked({
                from: active,
                destination: event.currentTarget.value,
              })
            }
          >
            {!current && (
              <option value="" disabled>
                {t(active)}
              </option>
            )}
            {choices.map(({ section }) => (
              <option key={section} value={section}>
                {t(section)}
              </option>
            ))}
          </select>
        </Field>
        <Button
          type="submit"
          variant="secondary"
          disabled={!next || next.section === active}
          aria-label={t("openSection")}
        >
          {t("openSectionShort")}
        </Button>
      </form>
    </nav>
  );
}

/** Keep historical direct links in their original route and enforce their earlier role boundaries. */
type PortalLmsProps = { legacy?: "classLog" | "reviews" };

export function PortalLms(props: PortalLmsProps) {
  return (
    <InternalLmsRoute>
      <ConnectedPortalLms {...props} />
    </InternalLmsRoute>
  );
}

function ConnectedPortalLms({ legacy }: PortalLmsProps) {
  const { t } = useTranslation("portalLms");
  const actor = useAuth().session!.user.id;
  const online = useOnline();
  const [params] = useSearchParams();
  const roles = useQuery(userRolesQuery(actor));
  const permissions = useQuery(permissionsQuery(actor));
  const access = portalLmsAccess(roles.data, permissions.data);
  const archive =
    legacy === "classLog" &&
    (params.has("session") || params.get("view") === "evidence");
  if (roles.isPending || permissions.isPending) return <Loading />;
  if (roles.isError)
    return isDatabasePermissionDenied(roles.error) ? (
      <PageNotFound />
    ) : (
      <ErrorState retry={() => void roles.refetch()} />
    );
  if (
    !access.available &&
    permissions.isError &&
    !isDatabasePermissionDenied(permissions.error)
  )
    return <ErrorState retry={() => void permissions.refetch()} />;
  const manageCompanyRatings =
    access.manageOrganisations &&
    permissions.data?.includes("courses.manage") === true;
  const availableSections = lmsSections
    .map(([section]) => section)
    .filter((section) => {
      if (section === "classes")
        return access.organisationClasses || access.courseStaff;
      if (section === "participants")
        return access.organisationParticipants || access.courseStaff;
      if (section === "programmes") return access.programmes;
      if (section === "classLog") return access.classLog;
      if (section === "analytics") return access.courseStaff;
      if (section === "instructorRatings")
        return manageCompanyRatings || roles.data?.includes("client");
      if (section === "readiness") return access.readiness;
      if (section === "reviews") return access.review;
      return access.workspace;
    });
  const global = availableSections.filter(
    (section) =>
      section !== "classLog" &&
      (section !== "classes" || access.organisationClasses) &&
      (section !== "participants" || access.organisationParticipants),
  );
  const selected = legacy ?? params.get("view") ?? global[0];
  const section = availableSections.find((key) => key === selected);
  const scoped = (Object.keys(courseActions) as CourseTool[]).find(
    (key) => key === selected,
  );
  const directory =
    section === "classes"
      ? access.organisationClasses
      : section === "participants" && access.organisationParticipants;
  const companyDirectory = directory && !params.has("course");
  const courseTool =
    access.workspace &&
    !companyDirectory &&
    ((scoped !== "classes" && scoped !== "participants") || access.courseStaff)
      ? scoped
      : undefined;
  if (archive && (access.classLog || access.archive))
    return (
      <Suspense fallback={<Loading />}>
        <Delivery />
      </Suspense>
    );
  const tool = section ?? courseTool;
  if (
    !tool ||
    (!courseTool &&
      !companyDirectory &&
      (tool === "classes" || tool === "participants"))
  )
    return <PageNotFound />;
  // Old course-tool bookmarks still resolve. Day-to-day course tasks live in the course workspace.
  const visible =
    section && !global.includes(section) && !courseTool
      ? [...global, section]
      : global;
  return (
    <div className="portal-lms">
      {tool !== "classLog" &&
        tool !== "reviews" &&
        tool !== "readiness" &&
        tool !== "analytics" && (
          <PageHeading
            title={t("title")}
            description={tool === "courses" ? t("description") : undefined}
          />
        )}
      <LmsNavigation
        active={tool}
        visible={visible}
        company={access.manageOrganisations ? params.get("company") : null}
      />
      <div
        className="portal-lms-content"
        id={lmsContentId}
        tabIndex={-1}
        role="group"
        aria-label={t(tool)}
      >
        {!online ? (
          <Notice>{t("offline")}</Notice>
        ) : (
          <Suspense fallback={<Loading />}>
            {tool === "courses" && access.learner && (
              <Suspense fallback={null}>
                <Invitations actor={actor} />
              </Suspense>
            )}
            {tool === "courses" && (
              <CourseDirectory
                key={actor}
                actor={actor}
                planning={
                  permissions.data?.includes("courses.manage")
                    ? "manageCourses"
                    : roles.data?.includes("client")
                      ? "planCourses"
                      : undefined
                }
              />
            )}
            {tool === "readiness" && <Readiness />}
            {tool === "analytics" && <LearningAnalytics />}
            {tool === "instructorRatings" && (
              <CompanyDirectory
                key={`${actor}:${tool}`}
                actor={actor}
                view="ratings"
                manageOrganisations={manageCompanyRatings}
              />
            )}
            {companyDirectory &&
              (tool === "classes" || tool === "participants") && (
                <CompanyDirectory
                  key={`${actor}:${tool}`}
                  actor={actor}
                  view={tool}
                  manageOrganisations={access.manageOrganisations}
                  canManageParticipants={access.organisationParticipants}
                />
              )}
            {courseTool && (
              <CourseToolPicker
                key={courseTool}
                actor={actor}
                tool={courseTool}
                library={canOpenPortalMaterials(roles.data, permissions.data)}
              />
            )}
            {tool === "classLog" && <Delivery />}
            {tool === "reviews" && <Reviews />}
            {tool === "programmes" && (
              <Programmes
                actor={actor}
                audience={
                  permissions.data?.includes("courses.manage")
                    ? "staff"
                    : roles.data?.includes("client")
                      ? "company"
                      : "participant"
                }
                allowCourseTemplates={
                  roles.data?.includes("client") ||
                  permissions.data?.includes("courses.manage")
                }
              />
            )}
          </Suspense>
        )}
      </div>
    </div>
  );
}
