/** The CMS LMS opens existing tenant-scoped tools directly and leaves course authority to their APIs. */
import { lazy, Suspense, useId } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  Armchair,
  ArrowRight,
  ChartColumnIncreasing,
  BookOpen,
  CalendarDays,
  ClipboardCheck,
  ClipboardList,
  ListTodo,
  FileText,
  FolderInput,
  GraduationCap,
  ListChecks,
  MessagesSquare,
  NotebookPen,
  Star,
  TableProperties,
  UserRoundCheck,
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
import { useOnline } from "../../lib/online";
import { dateTime } from "../../lib/dates";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { useAuth } from "../auth/auth-context";
import {
  courseHubQuery,
  courseWorkspaceQuery,
  type CourseOverview,
  type CourseWorkspace,
} from "./api";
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

const toolGroups = [
  {
    label: "teachingGroup",
    tone: "blue",
    tools: [
      ["courses", GraduationCap, "blue"],
      ["dates", CalendarDays, "blue"],
      ["curriculum", BookOpen, "mint"],
      ["materials", FileText, "blue"],
      ["courseChat", MessagesSquare, "coral"],
    ],
  },
  {
    label: "assessmentGroup",
    tone: "violet",
    tools: [
      ["activities", ClipboardList, "blue"],
      ["assignments", FolderInput, "mint"],
      ["exams", ClipboardCheck, "amber"],
      ["grades", TableProperties, "violet"],
      ["reviews", Star, "violet"],
    ],
  },
  {
    label: "organisationGroup",
    tone: "mint",
    tools: [
      ["attendance", UserRoundCheck, "amber"],
      ["analytics", ChartColumnIncreasing, "violet"],
      ["classes", Armchair, "mint"],
      ["participants", Users, "coral"],
      ["programmes", ListChecks, "violet"],
      ["readiness", ListTodo, "amber"],
      ["classLog", NotebookPen, "mint"],
    ],
  },
] as const;

type Tool = (typeof toolGroups)[number]["tools"][number][0];
type CourseTool = Exclude<
  Tool,
  "courses" | "classLog" | "reviews" | "programmes" | "readiness" | "analytics"
>;
type Action = { label: string; anchor: string };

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
} satisfies Record<CourseTool, Action>;

/** Derive available actions once the selected course has returned its current audience. */
function actionsFor(tool: CourseTool, course: CourseWorkspace): Action[] {
  const { staff, client, learner } = course.access;
  switch (tool) {
    case "attendance":
      if (!course.sessions.length) return [];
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
      return staff && (course.lms_enabled || course.sessions.length > 0)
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
      if (
        staff ||
        learner ||
        course.exams.can_edit ||
        course.exams.documents.length > 0
      ) {
        actions.push(courseActions.exams);
      }
      if (staff || learner || (client && course.exams.required)) {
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

/** Use the existing scoped catalogue and load only the explicitly selected course detail. */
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
  function pickCourse(id: string) {
    const next = new URLSearchParams(params);
    if (id) next.set("course", id);
    else next.delete("course");
    setParams(next, { replace: true });
  }
  const catalogue = useQuery({
    ...courseHubQuery(actor),
    refetchOnMount: "always",
  });
  const courses = catalogue.data ?? [];
  const availableCourses =
    catalogue.isFetchedAfterMount && catalogue.isSuccess ? courses : [];
  const courseId = picked
    ? (availableCourses.find((course) => course.id === picked)?.id ?? "")
    : availableCourses.length === 1
      ? availableCourses[0].id
      : "";
  const needsWorkspace = tool !== "materials" && tool !== "dates";
  const workspace = useQuery({
    ...courseWorkspaceQuery(actor, courseId),
    enabled: Boolean(courseId && needsWorkspace),
    // A scoped course can become enabled after the catalogue revalidates.
    staleTime: 0,
    refetchOnMount: "always",
    retry: false,
  });
  const current =
    workspace.isFetchedAfterMount && workspace.isSuccess
      ? workspace.data
      : undefined;
  const actions = !needsWorkspace
    ? [courseActions[tool]]
    : current
      ? actionsFor(tool, current)
      : [];
  const syllabus =
    tool === "curriculum" && actions.length === 0
      ? current?.syllabus?.trim()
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
      {catalogue.isError ? (
        <ErrorState retry={() => void catalogue.refetch()} />
      ) : catalogue.isPending || !catalogue.isFetchedAfterMount ? (
        <Loading />
      ) : courses.length === 0 ? (
        <p>{t("empty")}</p>
      ) : (
        <>
          <Field id={field} label={t("course")}>
            <select
              id={field}
              value={courseId}
              onChange={(event) => pickCourse(event.target.value)}
            >
              <option value="">{t("course")}</option>
              {courses.map((course) => (
                <option key={course.id} value={course.id}>
                  {[
                    course.title,
                    course.organisation_name,
                    course.starts_at &&
                      dateTime(
                        course.starts_at,
                        i18n.language,
                        course.time_zone,
                      ),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </option>
              ))}
            </select>
          </Field>
          {picked && !courseId && <Notice>{t("courseUnavailable")}</Notice>}
          {courseId &&
            (needsWorkspace &&
            (workspace.isPending ||
              (workspace.isFetching && !workspace.isFetchedAfterMount)) ? (
              <Loading />
            ) : needsWorkspace &&
              workspace.isError &&
              !isDatabasePermissionDenied(workspace.error) ? (
              <ErrorState retry={() => void workspace.refetch()} />
            ) : links.length === 0 || (needsWorkspace && workspace.isError) ? (
              <Notice>{t("unavailable")}</Notice>
            ) : (
              <>
                {syllabus && (
                  <div className="portal-lms-syllabus">
                    <h3>{t("courseSyllabus")}</h3>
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
              </>
            ))}
        </>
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
function CourseScheduleProgress({ course }: { course: CourseOverview }) {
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
function CourseDirectory({ actor }: { actor: string }) {
  const { t, i18n } = useTranslation("portalLms");
  const catalogue = useQuery({
    ...courseHubQuery(actor),
    refetchOnMount: "always",
  });
  if (catalogue.isError)
    return <ErrorState retry={() => void catalogue.refetch()} />;
  if (catalogue.isPending || !catalogue.isFetchedAfterMount) return <Loading />;
  if (catalogue.data.length === 0) return <p>{t("empty")}</p>;
  const accents = courseCardAccents(catalogue.data);
  return (
    <section className="portal-lms-directory" aria-label={t("courses")}>
      <h2>{t("courses")}</h2>
      <ul className="portal-lms-courses">
        {catalogue.data.map((course) => (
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
                    {new Intl.ListFormat(i18n.language).format(
                      course.instructor_names,
                    )}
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
    </section>
  );
}

function lmsDestination(tool: Tool, course: string | null) {
  const params = new URLSearchParams();
  if (tool !== "courses") params.set("view", tool);
  if (course) params.set("course", course);
  return params.size ? `/lms?${params}` : "/lms";
}

/** Compact mobile selector and grouped links use the same available destinations. */
function LmsNavigation({
  active,
  course,
  visible,
}: {
  active: Tool;
  course: string | null;
  visible: Tool[];
}) {
  const { t } = useTranslation("portalLms");
  const field = useId();
  const navigate = useNavigate();
  const groups = toolGroups
    .map(({ label, tone, tools }) => ({
      label,
      tone,
      tools: tools.filter(([tool]) => visible.includes(tool)),
    }))
    .filter(({ tools }) => tools.length);
  return (
    <nav className="portal-lms-navigation" aria-label={t("sections")}>
      <div className="portal-lms-nav-mobile">
        <Field id={field} label={t("sectionSelect")}>
          <select
            id={field}
            value={active}
            onChange={(event) => {
              const selected = visible.find(
                (tool) => tool === event.currentTarget.value,
              );
              if (selected) void navigate(lmsDestination(selected, course));
            }}
          >
            {groups.map(({ label, tools }) => (
              <optgroup key={label} label={t(label)}>
                {tools.map(([tool]) => (
                  <option key={tool} value={tool}>
                    {t(tool)}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        </Field>
      </div>
      <div className="portal-lms-nav-groups">
        {groups.map(({ label, tone, tools }) => (
          <section
            key={label}
            className="portal-lms-nav-group"
            data-tone={tone}
          >
            <h2>{t(label)}</h2>
            <div className="portal-lms-nav-links">
              {tools.map(([tool, Icon, tone]) => (
                <Link
                  key={tool}
                  className="tone-card"
                  data-tone={tone}
                  to={lmsDestination(tool, course)}
                  aria-current={active === tool ? "page" : undefined}
                >
                  <Icon size={18} aria-hidden="true" />
                  <strong>{t(tool)}</strong>
                </Link>
              ))}
            </div>
          </section>
        ))}
      </div>
    </nav>
  );
}

/** Keep historical direct links in their original route and enforce their earlier role boundaries. */
export function PortalLms({ legacy }: { legacy?: "classLog" | "reviews" }) {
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
  if (roles.isPending || (!access.available && permissions.isPending))
    return <Loading />;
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
  const visible: Tool[] = toolGroups
    .flatMap(({ tools }) => tools.map(([tool]) => tool))
    .filter((tool) => {
      if (tool === "classes")
        return access.courseStaff || access.organisationClasses;
      if (tool === "participants")
        return access.courseStaff || access.organisationParticipants;
      if (tool === "programmes") return access.programmes;
      if (tool === "classLog") return access.classLog;
      if (tool === "analytics") return access.courseStaff;
      if (tool === "readiness") return access.readiness;
      if (tool === "reviews") return access.review;
      return access.workspace;
    });
  const selected = legacy ?? params.get("view") ?? visible[0];
  const tool = visible.find((key) => key === selected);
  if (archive && (access.classLog || access.archive))
    return (
      <Suspense fallback={<Loading />}>
        <Delivery />
      </Suspense>
    );
  if (!tool) return <PageNotFound />;
  const picker =
    tool !== "courses" &&
    tool !== "reviews" &&
    tool !== "classLog" &&
    tool !== "programmes" &&
    tool !== "readiness" &&
    tool !== "analytics";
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
        course={params.get("course")}
        visible={visible}
      />
      {!online ? (
        <Notice>{t("offline")}</Notice>
      ) : (
        <Suspense fallback={<Loading />}>
          {tool === "courses" && access.learner && (
            <Invitations actor={actor} />
          )}
          {tool === "courses" && <CourseDirectory actor={actor} />}
          {tool === "readiness" && <Readiness />}
          {tool === "analytics" && <LearningAnalytics />}
          {((tool === "classes" && access.organisationClasses) ||
            (tool === "participants" && access.organisationParticipants)) && (
            <CompanyDirectory
              key={`${actor}:${tool}`}
              actor={actor}
              view={tool}
              manageOrganisations={access.manageOrganisations}
              canManageParticipants={access.organisationParticipants}
            />
          )}
          {picker &&
            ((tool !== "classes" && tool !== "participants") ||
              access.courseStaff) && (
              <CourseToolPicker
                key={tool}
                actor={actor}
                tool={tool}
                library={canOpenPortalMaterials(roles.data, permissions.data)}
              />
            )}
          {tool === "classLog" && <Delivery />}
          {tool === "reviews" && <Reviews />}
          {tool === "programmes" && (
            <Programmes
              actor={actor}
              allowCourseTemplates={
                roles.data?.includes("client") ||
                permissions.data?.includes("courses.manage")
              }
            />
          )}
        </Suspense>
      )}
    </div>
  );
}
