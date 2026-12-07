/** The CMS LMS opens existing tenant-scoped tools directly and leaves course authority to their APIs. */
import { lazy, Suspense, useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  Armchair,
  ArrowRight,
  BookOpen,
  ClipboardCheck,
  ListTodo,
  FileText,
  GraduationCap,
  ListChecks,
  MessagesSquare,
  NotebookPen,
  Star,
  Users,
} from "lucide-react";
import { Link, useSearchParams } from "react-router-dom";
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

const tools = [
  ["courses", GraduationCap, "blue"],
  ["classes", Armchair, "mint"],
  ["participants", Users, "coral"],
  ["curriculum", BookOpen, "mint"],
  ["programmes", ListChecks, "violet"],
  ["exams", ClipboardCheck, "amber"],
  ["materials", FileText, "blue"],
  ["courseChat", MessagesSquare, "coral"],
  ["readiness", ListTodo, "amber"],
  ["classLog", NotebookPen, "mint"],
  ["reviews", Star, "violet"],
] as const;

type Tool = (typeof tools)[number][0];
type CourseTool = Exclude<
  Tool,
  "courses" | "classLog" | "reviews" | "programmes" | "readiness"
>;
type Action = { label: string; anchor: string };

const courseActions = {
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
      if (staff || learner) {
        actions.push({ label: "openResults", anchor: "course-exam-results" });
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
  const [picked, setPicked] = useState("");
  const catalogue = useQuery({
    ...courseHubQuery(actor),
    refetchOnMount: "always",
  });
  const courses = catalogue.data ?? [];
  const courseId = courses.some((course) => course.id === picked)
    ? picked
    : courses.length === 1
      ? courses[0].id
      : "";
  const needsWorkspace = tool !== "materials";
  const workspace = useQuery({
    ...courseWorkspaceQuery(actor, courseId),
    enabled: Boolean(courseId && needsWorkspace),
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
              onChange={(event) => setPicked(event.target.value)}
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
  const visible = tools.filter(([tool]) => {
    if (tool === "classes")
      return access.courseStaff || access.organisationClasses;
    if (tool === "participants")
      return access.courseStaff || access.organisationParticipants;
    if (tool === "programmes") return access.programmes;
    if (tool === "classLog") return access.classLog;
    if (tool === "readiness") return access.readiness;
    if (tool === "reviews") return access.review;
    return access.workspace;
  });
  const selected = legacy ?? params.get("view") ?? visible[0]?.[0];
  const tool = visible.find(([key]) => key === selected)?.[0];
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
    tool !== "readiness";
  return (
    <div className="portal-lms">
      {tool !== "classLog" && tool !== "reviews" && tool !== "readiness" && (
        <PageHeading
          title={t("title")}
          description={tool === "courses" ? t("description") : undefined}
        />
      )}
      <nav
        className="section-navigation portal-lms-navigation"
        aria-label={t("sections")}
      >
        {visible.map(([key, Icon, tone]) => (
          <Link
            key={key}
            className="tone-card"
            data-tone={tone}
            to={key === "courses" ? "/lms" : `/lms?view=${key}`}
            aria-current={tool === key ? "page" : undefined}
          >
            <Icon size={20} aria-hidden="true" /> <strong>{t(key)}</strong>
          </Link>
        ))}
      </nav>
      {!online ? (
        <Notice>{t("offline")}</Notice>
      ) : (
        <Suspense fallback={<Loading />}>
          {tool === "courses" && access.learner && (
            <Invitations actor={actor} />
          )}
          {tool === "courses" && <CourseDirectory actor={actor} />}
          {tool === "readiness" && <Readiness />}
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
