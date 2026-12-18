import { CourseCloseout } from "./course-closeout";
import { CourseTimeline } from "../../components/course-timeline";
/** Operational course workspace: scoped preparation, contacts, dates and exact shared file versions. */
import { useRequestKey } from "../../lib/request-key";
import {
  lazy,
  Suspense,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useDeadlineClock } from "../../lib/deadline-clock";
import { Link, useLocation, useNavigate, useParams } from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { parseTextExamRevision } from "../../lib/course-text-exam-link";
import {
  CalendarDays,
  CheckCircle2,
  ChevronLeft,
  Clock,
  Plus,
  Video,
} from "lucide-react";
import { DateTime } from "luxon";
import { useAuth } from "../auth/auth-context";
import { clientRequestPath } from "../commercial/client-request-link";
import { useOnline } from "../../lib/online";
import { dateTime, zonedInstant } from "../../lib/dates";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { InternalLmsRoute } from "./internal-lms-route";
import { PageNotFound } from "../../components/page-not-found";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { contactEmailLink, contactPhoneLink } from "../profile/contact-api";
import { refreshCourseContactViews } from "../operations/course-contact-cache";
import { CourseJsonViewButton } from "../operations/course-json-view";
import {
  courseAction,
  type CourseWorkspace,
  type QuizQuestion,
  courseCompletionStatusKey,
  useCourseCompletionStatus,
  courseWorkspaceKey,
  courseWorkspaceQuery,
  repeatCourse,
} from "./api";
import "./i18n";
import "./competencies-i18n";
import "./learning.css";
import { CourseDestinations } from "./destinations";
import { CourseWelcomeContent } from "./welcome-content";
import { QuizPoolStart } from "./quiz-pool-start";
import { quizPoolDrawCount } from "./quiz-pool-schema";
import { QuizAttempt } from "./quiz-attempt";
import { H5pAttribution } from "./h5p-attribution";
import { QuestionBank } from "./question-bank";
import { questionBankAction, questionBankKey } from "./question-bank-api";
import { CourseMeetingLinkEditor } from "./meeting-link";
import { CourseTeachingChecklist } from "./course-teaching-checklist";
import { courseClassroom } from "./meeting-url";
import { CourseExams } from "./exams";
import { CourseExamCard } from "./course-exam-card";
import {
  ExamGrades,
  ExamSchedule,
  ExamTimeAllowance,
  LearnerExam,
  PublishedExamResults,
} from "./timed-exam";
import { timedExamNavigationQuery, timedExamQuery } from "./timed-exam-api";
import { AttendancePanel, PersonalAttendancePanel } from "./attendance";
import { CourseParticipationReport } from "./course-participation-report";
import { AcademyInstructors } from "./academy-instructors";
import { AcademyCoursePublication } from "./academy-publication";
import { AcademyCompanyInvitation } from "./academy-company-invitation";
import { CourseEnrolmentsPanel, CourseWithdrawal } from "./enrolments";
import { CourseChat } from "./course-chat";
import { CourseClasses } from "./course-classes";
import { DownloadButton, Resources } from "./resources";
import { CourseSubmissions } from "./course-submissions";
import { CourseEvaluations } from "./course-evaluations";
import { CourseAuthoring } from "./course-authoring";
import { ClearCourseDraftContext } from "./course-draft-context";
import { CourseDraftSession } from "./course-draft-session";
import { CourseGradebook } from "./course-gradebook";
import {
  CompletionRequirements,
  StaffCompletionRequirements,
} from "./course-completion-status";

declare const __PORTAL_INTERNAL_EDITION__: boolean;

const CourseSeriesRevision = lazy(
  () => import("../operations/course-series-revision"),
);

const CourseWeightedGradebook = lazy(() =>
  import("./course-weighted-gradebook").then((module) => ({
    default: module.CourseWeightedGradebook,
  })),
);
const CourseStatistics = lazy(() =>
  import("./course-statistics").then((module) => ({
    default: module.CourseStatistics,
  })),
);
const CourseAssignments = lazy(() =>
  import("./course-assignments").then((module) => ({
    default: module.CourseAssignments,
  })),
);
const CourseQuestions = lazy(() =>
  import("./course-questions").then((module) => ({
    default: module.CourseQuestions,
  })),
);
const CourseCompetencies = lazy(() =>
  import("./competencies").then((module) => ({
    default: module.CourseCompetencies,
  })),
);
const CourseTextExam = lazy(() =>
  import("./course-text-exam").then((module) => ({
    default: module.CourseTextExam,
  })),
);
const CoursePeerFeedback = lazy(() =>
  import("./peer-feedback").then((module) => ({
    default: module.CoursePeerFeedback,
  })),
);
const CoursePortfolio = lazy(() =>
  import("./portfolio").then((module) => ({ default: module.CoursePortfolio })),
);
const CourseXapiExport = lazy(() =>
  import("./course-xapi-export").then((module) => ({
    default: module.CourseXapiExport,
  })),
);
const ScormPackageReview = lazy(() =>
  import("./scorm-package-review").then((module) => ({
    default: module.ScormPackageReview,
  })),
);
const CourseScormPlayer = lazy(() =>
  import("./course-scorm-player").then((module) => ({
    default: module.CourseScormPlayer,
  })),
);
const CourseH5pPlayback = lazy(() =>
  import("./course-h5p-playback").then((module) => ({
    default: module.CourseH5pPlayback,
  })),
);
const CourseCompletionPolicyEditor = lazy(() =>
  import("./course-completion-policy").then((module) => ({
    default: module.CourseCompletionPolicyEditor,
  })),
);
const CourseLtiTools = lazy(() =>
  import("./lti-course").then((module) => ({ default: module.CourseLtiTools })),
);
const CoursePreparationPanel = lazy(() =>
  import("../readiness/readiness").then((module) => ({
    default: module.CoursePreparationPanel,
  })),
);
type WorkProps = { course: CourseWorkspace; actor: string };
type ActivityProps = WorkProps & { academy?: "active" | "grace" };

/** Confirms an authorized course mutation before invalidating only this account’s workspace. */
function useAction(course: string, actor: string, academy = false) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      action,
      payload = {},
      version = 0,
    }: {
      action: string;
      payload?: Record<string, unknown>;
      version?: number;
    }) =>
      academy
        ? courseAction(course, action, payload, version, true)
        : courseAction(course, action, payload, version),
    onSuccess: async (_, { action }) => {
      if (action === "contact_select") {
        await refreshCourseContactViews(client, actor);
        return;
      }
      await client.invalidateQueries({
        queryKey: courseWorkspaceKey(actor, course),
      });
      if (
        action === "quiz_attempt" ||
        action === "quiz_config" ||
        action === "completion_issue" ||
        action === "completion_revoke"
      ) {
        await client.invalidateQueries({
          queryKey: courseCompletionStatusKey(actor, course),
        });
      }
    },
  });
}

/** Presents confirmed mutation status without translating authored course content. */
function Result({ error, success }: { error: boolean; success?: boolean }) {
  const { t } = useTranslation("learning");
  return error ? (
    <Notice kind="error">{t("saveError")}</Notice>
  ) : success ? (
    <Notice>{t("saved")}</Notice>
  ) : null;
}

/** Shows client-visible shared preparation and server-confirmed staff checklist changes. */
function Preparation({ course, actor, academy }: ActivityProps) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const save = useAction(course.id, actor, Boolean(academy));
  const [label, setLabel] = useState("");
  const [visible, setVisible] = useState(true);
  const request = useRequestKey();
  return (
    <section
      id="teaching-preparation"
      tabIndex={-1}
      className="panel learning-panel"
      aria-label={t("preparation")}
    >
      <h2>{t("preparation")}</h2>
      <p>{t("preparationHelp")}</p>
      <p className="learning-progress">
        {t("preparationCount", {
          done: course.preparation.filter((x) => x.done).length,
          total: course.preparation.length,
        })}
      </p>
      <ul className="learning-checklist">
        {course.preparation.map((item) => (
          <li key={item.id}>
            <label>
              <input
                type="checkbox"
                checked={item.done}
                disabled={
                  !online ||
                  academy === "grace" ||
                  !course.access.staff ||
                  save.isPending
                }
                onChange={(event) =>
                  save.mutate({
                    action: "preparation_toggle",
                    payload: { id: item.id, done: event.target.checked },
                    version: item.version,
                  })
                }
              />
              {item.label}
            </label>
          </li>
        ))}
      </ul>
      {course.access.manager && academy !== "grace" && (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            const values = { label: label.trim(), client_visible: visible };
            save.mutate(
              {
                action: "preparation_create",
                payload: academy
                  ? {
                      ...values,
                      request_id: request.forInput(JSON.stringify(values)),
                    }
                  : values,
              },
              {
                onSuccess: () => {
                  setLabel("");
                  request.clear();
                },
              },
            );
          }}
        >
          <Field id="preparation-label" label={t("newPreparation")}>
            <input
              id="preparation-label"
              value={label}
              maxLength={300}
              required
              onChange={(event) => setLabel(event.target.value)}
            />
          </Field>
          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={visible}
              onChange={(event) => setVisible(event.target.checked)}
            />
            {t("clientVisible")}
          </label>
          <Button disabled={!online || save.isPending || !label.trim()}>
            {t("add")}
          </Button>
        </form>
      )}
      <Result error={save.isError} />
    </section>
  );
}

/** Save only the current caller's course notebook. The server owns its revision. */
function AcademyNotebook({ course, actor, academy }: ActivityProps) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const note = course.notebook;
  const [body, setBody] = useState(note?.body ?? "");
  const save = useAction(course.id, actor, true);
  return (
    <section className="panel learning-panel" aria-label={t("notebook")}>
      <h2>{t("notebook")}</h2>
      <p>{t("notebookHelp")}</p>
      {academy === "grace" ? (
        <p className="learning-pre">
          {note?.body || t("academyNotebookEmpty")}
        </p>
      ) : (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            save.mutate({
              action: "notebook",
              payload: { body },
              version: note?.version ?? 0,
            });
          }}
        >
          <Field id="academy-notebook-body" label={t("academyNotebookBody")}>
            <textarea
              rows={5}
              maxLength={12000}
              value={body}
              onChange={(event) => setBody(event.target.value)}
            />
          </Field>
          <Button
            type="submit"
            disabled={!online || save.isPending || body === (note?.body ?? "")}
          >
            {t("academySaveNotebook")}
          </Button>
          <Result error={save.isError} success={save.isSuccess} />
        </form>
      )}
    </section>
  );
}

/** Show the effective scoped contact and let permitted managers override it for one course. */
function CourseContact({
  course,
  actor,
  url,
  canEditContact,
  canEditMeeting = course.meeting_link?.can_edit === true,
}: WorkProps & {
  url: string | null;
  canEditContact: boolean;
  canEditMeeting?: boolean;
}) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const save = useAction(course.id, actor);
  const [draftContact, setDraftContact] = useState<{
    id: string;
    version: number;
  }>();
  const selected = draftContact?.id ?? course.selected_contact_id ?? "";
  const [copyStatus, setCopyStatus] = useState<{
    url: string;
    status: "success" | "error";
  } | null>(null);
  const email = course.contact?.email
    ? contactEmailLink(course.contact.email)
    : null;
  const phone = course.contact?.phone
    ? contactPhoneLink(course.contact.phone)
    : null;
  const contactMethods = [course.contact?.email, course.contact?.phone].filter(
    Boolean,
  );
  return (
    <section className="panel learning-panel" aria-label={t("courseInfo")}>
      <h2>{t("courseInfo")}</h2>
      {url ? (
        <div className="form-actions">
          <a href={url} target="_blank" rel="noopener noreferrer">
            {t("teachingLink")}
          </a>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            onClick={async () => {
              setCopyStatus(null);
              try {
                await navigator.clipboard.writeText(url);
                setCopyStatus({ url, status: "success" });
              } catch {
                setCopyStatus({ url, status: "error" });
              }
            }}
          >
            {t("copyTeachingLink")}
          </Button>
          {copyStatus?.url === url && (
            <span role={copyStatus.status === "error" ? "alert" : "status"}>
              {t(
                copyStatus.status === "success"
                  ? "teachingLinkCopied"
                  : "teachingLinkCopyFailed",
              )}
              {copyStatus.status === "error" && <code> {url}</code>}
            </span>
          )}
        </div>
      ) : (
        <p>
          {course.meeting_link?.company_platform
            ? t("meetingCompanyPlatform")
            : course.venue}
        </p>
      )}
      {canEditMeeting && course.meeting_link && (
        <CourseMeetingLinkEditor
          actor={actor}
          courseId={course.id}
          current={course.meeting_link}
        />
      )}
      <h3>{t("contact")}</h3>
      {course.contact ? (
        <>
          <div className="form-actions">
            <strong>{course.contact.name}</strong>
            {course.contact_source && (
              <span className="badge">
                {t(`contactSource.${course.contact_source}`)}
              </span>
            )}
          </div>
          {contactMethods.length > 0 && (
            <p className="muted">{contactMethods.join(" · ")}</p>
          )}
          {(email || phone) && (
            <div className="form-actions">
              {email && <a href={email}>{t("writeEmail")}</a>}
              {phone && <a href={phone}>{t("call")}</a>}
            </div>
          )}
        </>
      ) : (
        <p>{t("noContact")}</p>
      )}
      {canEditContact && (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            save.mutate(
              {
                action: "contact_select",
                payload: { contact_id: selected || null },
                version: draftContact?.version ?? course.settings_version,
              },
              { onSuccess: () => setDraftContact(undefined) },
            );
          }}
        >
          <Field id="course-contact" label={t("selectContact")}>
            <select
              id="course-contact"
              value={selected}
              disabled={!online || save.isPending}
              onChange={(event) =>
                setDraftContact({
                  id: event.target.value,
                  version: draftContact?.version ?? course.settings_version,
                })
              }
            >
              <option value="">{t("defaultCourseContact")}</option>
              {course.contact_options.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          </Field>
          <p className="muted">{t("contactHelp")}</p>
          <Button
            disabled={
              !online ||
              save.isPending ||
              selected === (course.selected_contact_id ?? "")
            }
          >
            {t("save")}
          </Button>
        </form>
      )}
      <Result error={save.isError} success={save.isSuccess} />
    </section>
  );
}

/** Discloses server-held identity and the minimum-three aggregate policy accurately. */
function Feedback({ course, actor, academy }: ActivityProps) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const save = useAction(course.id, actor, Boolean(academy));
  const [rating, setRating] = useState(String(course.feedback?.rating ?? 5));
  const [comment, setComment] = useState(course.feedback?.comment ?? "");
  return (
    <section aria-label={t("feedback")}>
      <p>{t("feedbackPolicy")}</p>
      {academy === "grace" && course.feedback && (
        <>
          <p>{course.feedback.rating}/5</p>
          <p>{course.feedback.comment}</p>
        </>
      )}
      {academy !== "grace" &&
        (course.access.learner || course.access.client) &&
        course.ended && (
          <form
            onSubmit={(event) => {
              event.preventDefault();
              save.mutate({
                action: "feedback",
                payload: { rating: Number(rating), comment },
                version: course.feedback?.version ?? 0,
              });
            }}
          >
            <Field id="course-feedback-rating" label={t("rating")}>
              <select
                id="course-feedback-rating"
                value={rating}
                onChange={(event) => setRating(event.target.value)}
              >
                {[1, 2, 3, 4, 5].map((n) => (
                  <option value={n} key={n}>
                    {n}/5
                  </option>
                ))}
              </select>
            </Field>
            <Field id="course-feedback-comment" label={t("comment")}>
              <textarea
                id="course-feedback-comment"
                maxLength={2000}
                value={comment}
                onChange={(event) => setComment(event.target.value)}
              />
            </Field>
            <Button disabled={!online || save.isPending}>
              {t("saveFeedback")}
            </Button>
            <Result error={save.isError} success={save.isSuccess} />
          </form>
        )}
      {course.feedback_summary && (
        <>
          <p>{t("feedbackCount", { count: course.feedback_summary.count })}</p>
          {course.feedback_summary.average === null ? (
            <p>{t("feedbackThreshold")}</p>
          ) : (
            <>
              <strong>{course.feedback_summary.average}/5</strong>
              <ul>
                {course.feedback_summary.comments?.map((text, index) => (
                  <li key={index}>{text}</li>
                ))}
              </ul>
            </>
          )}
        </>
      )}
    </section>
  );
}
/** Publishes immutable quiz revisions rather than editing already accepted learner attempts. */
function QuizEditor({ course, actor, academy }: ActivityProps) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const save = useAction(course.id, actor, Boolean(academy));
  const [shuffle, setShuffle] = useState(false);
  const [drawCount, setDrawCount] = useState<string | null>(
    course.quiz?.pool ? String(course.quiz.pool.draw_count) : null,
  );
  const cache = useQueryClient();
  const saveFromBank = useMutation({
    mutationFn: (payload: Record<string, unknown>) =>
      questionBankAction(
        course.id,
        "configure",
        payload,
        course.quiz?.version ?? 0,
      ),
    onSuccess: () =>
      cache.invalidateQueries({
        queryKey: courseWorkspaceKey(actor, course.id),
      }),
  });
  const pending = save.isPending || saveFromBank.isPending;
  const conflict =
    typeof saveFromBank.error === "object" &&
    saveFromBank.error !== null &&
    "code" in saveFromBank.error &&
    saveFromBank.error.code === "PT409";
  const [questions, setQuestions] = useState<QuizQuestion[]>(
    course.quiz?.questions ?? [{ prompt: "", options: ["", ""], correct: 0 }],
  );
  const [pass, setPass] = useState(course.quiz?.pass_percent ?? 80);
  const [attempts, setAttempts] = useState(course.quiz?.max_attempts ?? 3);
  const [published, setPublished] = useState(course.quiz?.published ?? false);
  function update(index: number, patch: Partial<QuizQuestion>) {
    setQuestions((items) =>
      items.map((item, i) => (i === index ? { ...item, ...patch } : item)),
    );
  }
  const selected = new Set(
    questions.flatMap((question) =>
      question.source ? [question.source.question_id] : [],
    ),
  );
  const canPool = selected.size >= 2 && selected.size === questions.length;
  const validDraw =
    drawCount === null
      ? null
      : quizPoolDrawCount(Number(drawCount), questions.length, selected.size);
  const invalidPool = drawCount !== null && validDraw === null;
  const hasOnlyPlaceholder =
    questions.length === 1 &&
    !questions[0].source &&
    !questions[0].prompt &&
    questions[0].options.every((option) => !option);
  return (
    <>
      {course.lms_enabled && (
        <QuestionBank
          actor={actor}
          courseId={course.id}
          allowPackageImport={Boolean(academy)}
          selected={selected}
          canSelect={!pending && questions.length < 20}
          onSelect={(question) => {
            const selectedQuestion = {
              ...question.content,
              source: { question_id: question.id, revision: question.revision },
              h5p_attribution: question.h5p_attribution ?? undefined,
            };
            setQuestions((items) =>
              hasOnlyPlaceholder
                ? [selectedQuestion]
                : [...items, selectedQuestion],
            );
          }}
        />
      )}
      <form
        className="learning-quiz-editor"
        onSubmit={(event) => {
          event.preventDefault();
          if (pending || !online || invalidPool) return;
          const settings = {
            pass_percent: pass,
            max_attempts: attempts,
            published,
          };
          if (selected.size || shuffle) {
            save.reset();
            saveFromBank.mutate({
              ...settings,
              entries: questions.map((question) => question.source ?? question),
              shuffle: validDraw === null && shuffle,
              ...(validDraw === null ? {} : { draw_count: validDraw }),
            });
          } else {
            saveFromBank.reset();
            save.mutate({
              action: "quiz_config",
              payload: { ...settings, questions },
              version: course.quiz?.version ?? 0,
            });
          }
        }}
      >
        {questions.map((question, index) => (
          <fieldset key={index} disabled={pending}>
            <legend>{t("quizQuestion", { number: index + 1 })}</legend>
            {question.source ? (
              <>
                <p>{question.prompt}</p>
                {question.h5p_attribution && (
                  <H5pAttribution credits={question.h5p_attribution} />
                )}
                <ol className="list-decimal ps-6">
                  {question.options.map((option, position) => (
                    <li key={position}>
                      {position === question.correct ? (
                        <strong>{option}</strong>
                      ) : (
                        option
                      )}
                    </li>
                  ))}
                </ol>
                <p>
                  {t("correctAnswer")}:{" "}
                  {question.options[question.correct ?? 0]}
                </p>
                <p>
                  {t("questionBankSource", {
                    revision: question.source.revision,
                  })}
                </p>
              </>
            ) : (
              <>
                <label>
                  {t("prompt")}
                  <input
                    required
                    maxLength={500}
                    value={question.prompt}
                    onChange={(event) =>
                      update(index, { prompt: event.target.value })
                    }
                  />
                </label>
                <label>
                  {t("options")}
                  <textarea
                    required
                    value={question.options.join("\n")}
                    onChange={(event) =>
                      update(index, { options: event.target.value.split("\n") })
                    }
                  />
                </label>
                <label>
                  {t("correctAnswer")}
                  <select
                    value={question.correct ?? 0}
                    onChange={(event) =>
                      update(index, { correct: Number(event.target.value) })
                    }
                  >
                    {question.options.map((option, i) => (
                      <option value={i} key={i}>
                        {i + 1}. {option}
                      </option>
                    ))}
                  </select>
                </label>
              </>
            )}
            {(questions.length > 1 || question.source) && (
              <Button
                type="button"
                variant="ghost"
                onClick={() =>
                  setQuestions((items) =>
                    items.length === 1
                      ? [{ prompt: "", options: ["", ""], correct: 0 }]
                      : items.filter((_, i) => i !== index),
                  )
                }
              >
                {t("removeQuestion")}
              </Button>
            )}
          </fieldset>
        ))}
        <Button
          type="button"
          variant="secondary"
          disabled={pending || questions.length >= 20}
          onClick={() =>
            setQuestions((items) => [
              ...items,
              { prompt: "", options: ["", ""], correct: 0 },
            ])
          }
        >
          <Plus size={16} />
          {t("addQuestion")}
        </Button>
        <label>
          {t("passPercent")}
          <input
            type="number"
            min={50}
            max={100}
            value={pass}
            onChange={(event) => setPass(Number(event.target.value))}
          />
        </label>
        <label>
          {t("maxAttempts")}
          <input
            type="number"
            min={1}
            max={10}
            value={attempts}
            onChange={(event) => setAttempts(Number(event.target.value))}
          />
        </label>
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={published}
            onChange={(event) => setPublished(event.target.checked)}
          />
          {t("publishQuiz")}
        </label>
        {course.lms_enabled && (
          <>
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={drawCount !== null}
                disabled={pending || (drawCount === null && !canPool)}
                onChange={(event) =>
                  setDrawCount(event.target.checked ? "1" : null)
                }
              />
              {t("quizPoolUse")}
            </label>
            <p>{t("quizPoolHelp")}</p>
            {drawCount !== null && (
              <label>
                {t("quizPoolDrawCount")}
                <input
                  type="number"
                  min={1}
                  max={Math.max(1, questions.length - 1)}
                  required
                  value={drawCount}
                  disabled={pending}
                  onChange={(event) => setDrawCount(event.target.value)}
                />
              </label>
            )}
          </>
        )}
        {course.lms_enabled && drawCount === null && (
          <label className="checkbox-label">
            <input
              type="checkbox"
              checked={shuffle}
              onChange={(event) => setShuffle(event.target.checked)}
            />
            {t("questionBankShuffle")}
          </label>
        )}
        <Button disabled={!online || pending || invalidPool}>
          {t("saveQuiz")}
        </Button>
        {conflict && (
          <Notice kind="error">
            {t("questionBankConflict")}
            <Button
              type="button"
              variant="secondary"
              onClick={() => {
                saveFromBank.reset();
                void cache.invalidateQueries({
                  queryKey: courseWorkspaceKey(actor, course.id),
                });
                void cache.invalidateQueries({
                  queryKey: questionBankKey(actor, course.id),
                });
              }}
            >
              {t("questionBankReload")}
            </Button>
          </Notice>
        )}
        <Result
          error={save.isError || (saveFromBank.isError && !conflict)}
          success={save.isSuccess || saveFromBank.isSuccess}
        />
      </form>
    </>
  );
}
/** Chooses authoring or attempt controls from the authorized course DTO. */
function Quiz({ course, actor, academy }: ActivityProps) {
  const { t } = useTranslation("learning");
  return (
    <section className="panel learning-panel" aria-label={t("quiz")}>
      <h2>{t("quiz")}</h2>
      {academy === "grace" ? (
        course.quiz ? (
          <div>
            <ol>
              {course.quiz.questions.map((question, index) => (
                <li key={index}>
                  {question.prompt}
                  {question.h5p_attribution && (
                    <H5pAttribution credits={question.h5p_attribution} />
                  )}
                </li>
              ))}
            </ol>
            {course.quiz.last_score !== null && (
              <p>{t("score", { score: course.quiz.last_score })}</p>
            )}
          </div>
        ) : (
          <p>{t("noQuiz")}</p>
        )
      ) : course.access.staff ? (
        <QuizEditor
          key={course.quiz?.version ?? 0}
          course={course}
          actor={actor}
          academy={academy}
        />
      ) : course.quiz?.published && course.access.learner ? (
        course.quiz.pool && !course.quiz.pool.request_id ? (
          <QuizPoolStart actor={actor} course={course} />
        ) : (
          <QuizAttempt
            key={`${course.quiz.version}:${course.quiz.attempts}`}
            course={course}
            actor={actor}
            academy={academy === "active"}
          />
        )
      ) : (
        <p>{t("noQuiz")}</p>
      )}
    </section>
  );
}
/** Requests completion only after server attendance and current-quiz eligibility checks. */
function Completion({
  course,
  actor,
  academy,
  active,
}: ActivityProps & { active: boolean }) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const save = useAction(course.id, actor, Boolean(academy));
  const status = useCourseCompletionStatus(
    course,
    actor,
    null,
    active && !course.completion,
  );
  return (
    <section className="panel learning-panel" aria-label={t("completion")}>
      <h2>{t("completion")}</h2>
      <p>{t("completionHelp")}</p>
      {course.completion ? (
        <>
          <CheckCircle2 aria-hidden="true" />
          <DownloadButton
            kind="completion"
            id={course.completion.id}
            name="course-completion.pdf"
          />
        </>
      ) : active ? (
        <div className="space-y-3">
          <CompletionRequirements query={status} zone={course.time_zone} />
          {academy !== "grace" && (
            <Button
              disabled={
                !online ||
                save.isPending ||
                status.isError ||
                status.data?.state !== "ready"
              }
              onClick={() => save.mutate({ action: "completion_issue" })}
            >
              {t("issueCompletion")}
            </Button>
          )}
        </div>
      ) : null}
      <Result error={save.isError} />
    </section>
  );
}

/** List the course's issued completion documents and confirm an authorised revocation. */
function AcademyCompletionRegister({ course, actor, academy }: ActivityProps) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const save = useAction(course.id, actor, true);
  const [selected, setSelected] = useState<{ id: string; name: string }>();
  const [reason, setReason] = useState("");
  const issued = course.roster.flatMap(({ user_id, name, completion_id }) =>
    completion_id ? [{ user_id, name, id: completion_id }] : [],
  );
  if (!issued.length && !selected) return null;
  return (
    <section
      className="panel learning-panel"
      aria-label={t("courseCompletionDocuments")}
    >
      <h2>{t("courseCompletionDocuments")}</h2>
      <ul className="course-enrolment-roster">
        {issued.map(({ user_id, name, id }) => (
          <li key={user_id}>
            <strong>{name}</strong>
            <div className="course-enrolment-actions">
              <DownloadButton
                kind="completion"
                id={id}
                name="course-completion.pdf"
                label={t("downloadCompletionFor", { name })}
              />
              {academy === "active" && course.access.staff && (
                <Button
                  variant="secondary"
                  disabled={!online || save.isPending}
                  aria-label={t("revokeCompletionFor", { name })}
                  onClick={() => {
                    setSelected({ id, name });
                    setReason("");
                    save.reset();
                  }}
                >
                  {t("revokeCompletion")}
                </Button>
              )}
            </div>
          </li>
        ))}
      </ul>
      <Dialog
        open={academy === "active" && Boolean(selected)}
        title={t("revokeCompletion")}
        description={t("revokeCompletionFor", { name: selected?.name })}
        onOpenChange={(open) =>
          !open && !save.isPending && setSelected(undefined)
        }
      >
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (!selected || reason.trim().length < 3) return;
            save.mutate(
              {
                action: "completion_revoke",
                payload: { id: selected.id, reason: reason.trim() },
              },
              {
                onSuccess: () => setSelected(undefined),
              },
            );
          }}
        >
          <Field id="academy-completion-reason" label={t("revocationReason")}>
            <textarea
              value={reason}
              required
              minLength={3}
              maxLength={500}
              disabled={save.isPending}
              onChange={(event) => setReason(event.target.value)}
            />
          </Field>
          <Result error={save.isError} />
          <div className="form-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={save.isPending}
              onClick={() => setSelected(undefined)}
            >
              {t("enrolmentCancel")}
            </Button>
            <Button
              type="submit"
              disabled={!online || save.isPending || reason.trim().length < 3}
            >
              {t("enrolmentConfirm")}
            </Button>
          </div>
        </form>
      </Dialog>
    </section>
  );
}

/** Creates a new future request from the client’s delivered course without copying private learner data. */
function RepeatBooking({ course }: WorkProps) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  const request = course.repeat_request!;
  const retry = useRequestKey();
  const [sessions, setSessions] = useState(() => {
    const first = DateTime.fromISO(request.sessions[0].starts_at, {
      zone: course.time_zone,
    });
    const shift = Math.ceil(
      DateTime.now()
        .setZone(course.time_zone)
        .plus({ days: 7 })
        .diff(first, "days").days,
    );
    return request.sessions.map((item) => ({
      starts_at: DateTime.fromISO(item.starts_at, { zone: course.time_zone })
        .plus({ days: shift })
        .toFormat("yyyy-MM-dd'T'HH:mm"),
      ends_at: DateTime.fromISO(item.ends_at, { zone: course.time_zone })
        .plus({ days: shift })
        .toFormat("yyyy-MM-dd'T'HH:mm"),
    }));
  });
  const save = useMutation({
    mutationFn: async () => {
      const values = sessions.map((item) => {
        const starts_at = zonedInstant(item.starts_at, course.time_zone),
          ends_at = zonedInstant(item.ends_at, course.time_zone);
        if (!starts_at || !ends_at || ends_at <= starts_at)
          throw new Error("invalid_dates");
        return { starts_at, ends_at };
      });
      const signature = JSON.stringify(values);
      const retryId = retry.forInput(signature);
      return repeatCourse(request.id, values, retryId);
    },
  });
  return (
    <details className="panel learning-panel">
      <summary>{t("repeatBooking")}</summary>
      <p>{t("repeatHelp")}</p>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          save.mutate();
        }}
      >
        {sessions.map((session, index) => (
          <fieldset key={index}>
            <legend>
              {t("sessionNumber", { number: index + 1 })} · {course.time_zone}
            </legend>
            {(["starts_at", "ends_at"] as const).map((key) => (
              <label key={key}>
                {t(key)}
                <input
                  type="datetime-local"
                  required
                  value={session[key]}
                  onChange={(event) =>
                    setSessions((items) =>
                      items.map((item, n) =>
                        n === index
                          ? { ...item, [key]: event.target.value }
                          : item,
                      ),
                    )
                  }
                />
              </label>
            ))}
          </fieldset>
        ))}
        <Button disabled={!online || save.isPending}>
          {t("requestRepeat")}
        </Button>
        <Result error={save.isError} success={save.isSuccess} />
        {save.isSuccess && (
          <Link to={clientRequestPath()}>{t("viewRequest")}</Link>
        )}
      </form>
    </details>
  );
}

const LessonLogList = lazy(() =>
  import("../changes/course-lesson-log").then(({ LessonLogList }) => ({
    default: LessonLogList,
  })),
);

/** Managers read signed course entries; a current lecturer sees their own open entries. */
function CourseLessonLogSection({ course, actor }: WorkProps) {
  const { t } = useTranslation("learning");
  const scope = course.access.teacher
    ? "own"
    : course.access.manager
      ? "management"
      : "customer";
  return (
    <section className="panel delivery-stack lesson-log-panel">
      <h2>{t("workspaceLessonLog")}</h2>
      <Suspense fallback={<Loading />}>
        <LessonLogList actor={actor} scope={scope} courseRunId={course.id} />
      </Suspense>
    </section>
  );
}

function CourseStatisticsSection({
  course,
  actor,
  showRegister,
}: WorkProps & { showRegister: boolean }) {
  return (
    <div
      id="course-statistics"
      className="course-workspace-anchor"
      tabIndex={-1}
    >
      <Suspense fallback={<Loading />}>
        <CourseStatistics
          actor={actor}
          run={course.id}
          showRegister={showRegister}
        />
      </Suspense>
    </div>
  );
}

function CourseReadinessSection({ course, actor }: WorkProps) {
  const { t } = useTranslation("learning");
  return (
    <section
      id="course-readiness"
      className="course-workspace-anchor"
      tabIndex={-1}
    >
      <h2>{t("courseReadiness")}</h2>
      {(course.access.manager || course.access.teacher) && (
        <Link to={`/readiness/${course.id}`}>{t("openPreparationTasks")}</Link>
      )}
      <Suspense fallback={<Loading />}>
        <CoursePreparationPanel run={course.id} actor={actor} />
      </Suspense>
    </section>
  );
}

const StructuredDelivery = lazy(
  () => import("../training/structured-delivery"),
);

const AuthorizedTrainingBlockCourseDetails = lazy(() =>
  import("@edition-training-block-course").then((module) => ({
    default: module.AuthorizedTrainingBlockCourseDetails,
  })),
);

/** Read and change the actual date plan at the dedicated, shareable schedule. */
function CourseSchedule({
  course,
  writable,
}: {
  course: CourseWorkspace;
  writable: boolean;
}) {
  const { t, i18n } = useTranslation("learning");
  const actor = useAuth().session!.user.id;
  const schedule = (sessionDetails?: (id: string) => ReactNode) => (
    <CourseTimeline
      sessions={course.sessions}
      history={course.access.staff ? { actor, courseId: course.id } : undefined}
      label={t("courseTimeline")}
      language={i18n.language}
      zone={course.time_zone}
      className="course-workspace-sessions"
      sessionDetails={sessionDetails}
    />
  );
  return (
    <section className="panel learning-panel">
      <h2>{t("workspaceSchedule")}</h2>
      <Suspense fallback={schedule()}>
        <StructuredDelivery
          course={course.id}
          zone={course.time_zone}
          actor={actor}
          allowEdit={writable && course.access.manager}
          renderSchedule={schedule}
        />
      </Suspense>
    </section>
  );
}

/** Keep non-Premium course facts separate from learning files and interactions. */
function CourseBasics({
  course,
  actor,
  internal,
}: WorkProps & { internal: boolean }) {
  const { t } = useTranslation("learning");
  return (
    <>
      <section className="panel learning-panel">
        <h2>{t("courseOverview")}</h2>
        <p className="preserve-text">{course.description}</p>
        <p className="preserve-text">{course.syllabus}</p>
        {course.delivery_type !== "online" && course.venue && (
          <p>{course.venue}</p>
        )}
      </section>
      {internal &&
        (course.access.manager || course.access.teacher) &&
        course.training_block_job_id && (
          <Suspense fallback={null}>
            <AuthorizedTrainingBlockCourseDetails
              actor={actor}
              jobId={course.training_block_job_id}
              nativeDescription={course.description}
            />
          </Suspense>
        )}
    </>
  );
}

/** React Router can resolve a fragment before the authorised course has loaded. */
function useCourseSectionScroll(
  section: string,
  targetId = section,
  legacy = false,
) {
  const { hash, pathname } = useLocation();
  useEffect(() => {
    if (!hash || (!legacy && hash !== "#" + section && hash !== "#" + targetId))
      return;
    const frame = window.requestAnimationFrame(() => {
      const target = document.getElementById(targetId);
      target?.focus({ preventScroll: true });
      target?.scrollIntoView?.({ block: "start" });

      // The desktop menu is its own scroll surface. Bring its selected item
      // into view without scrolling the course away from the focused content.
      const menu = document.querySelector<HTMLElement>(
        ".course-room-desktop-navigation",
      );
      const active = menu?.querySelector('[aria-current="location"]');
      if (menu?.clientHeight && active) {
        const bounds = menu.getBoundingClientRect();
        const item = active.getBoundingClientRect();
        if (item.bottom > bounds.bottom)
          menu.scrollTop += item.bottom - bounds.bottom;
        if (item.top < bounds.top) menu.scrollTop -= bounds.top - item.top;
      }
    });
    return () => window.cancelAnimationFrame(frame);
  }, [hash, legacy, pathname, section, targetId]);
}

/** A read-only view over the course's already scoped current participant rows. */
function CourseParticipants({
  course,
  canManageEnrolments,
  seeRegister,
}: {
  course: CourseWorkspace;
  canManageEnrolments: boolean;
  seeRegister: boolean;
}) {
  const { t } = useTranslation("learning");
  const { pathname, search } = useLocation();
  return (
    <section className="panel learning-panel">
      <h2>{t("workspaceParticipants")}</h2>
      {course.lms_enabled &&
        (course.roster.length ? (
          <ul className="course-enrolment-roster">
            {course.roster.map((person) => (
              <li key={person.user_id}>
                <strong>{person.name}</strong>
                <span
                  className="badge"
                  data-tone={person.status === "completed" ? "mint" : undefined}
                >
                  {t(
                    person.status === "completed"
                      ? "enrolmentCompleted"
                      : "enrolmentEnrolled",
                  )}
                </span>
              </li>
            ))}
          </ul>
        ) : (
          <p>{t("workspaceNoParticipants")}</p>
        ))}
      <div className="form-actions">
        {canManageEnrolments && (
          <Button asChild variant="secondary">
            <Link to={{ pathname, search, hash: "#course-enrolments" }}>
              {t("workspaceEnrolments")}
            </Link>
          </Button>
        )}
        {seeRegister && (
          <Button asChild variant="secondary">
            <Link to={{ pathname, search, hash: "#course-register" }}>
              {t("workspaceRegister")}
            </Link>
          </Button>
        )}
      </div>
    </section>
  );
}

/** Keep sections mounted so mobile navigation preserves forms and draft state. */
// Defer private panel reads until navigation, then retain mounted form drafts.
function useVisitedCourseSections(current: string) {
  const [visited, setVisited] = useState<string[]>([current]);
  if (!visited.includes(current)) setVisited([...visited, current]);
  return (section: string) => current === section || visited.includes(section);
}

function courseSectionFromHash(hash: string) {
  return hash === "#course-preparation" ? "course-readiness" : hash.slice(1);
}

type RoomGroup = {
  label: string;
  tone: string;
  sections: { id: string; label: string }[];
};

/** Let keyboard users browse every option before a confirmed section change moves focus. */
function CourseRoomSectionPicker({
  groups,
  currentSection,
  onOpen,
}: {
  groups: RoomGroup[];
  currentSection: string;
  onOpen: (section: string) => void;
}) {
  const { t } = useTranslation("learning");
  const [picked, setPicked] = useState(currentSection);
  const available = groups.some(({ sections }) =>
    sections.some(({ id }) => id === picked),
  );
  const selected = available ? picked : currentSection;
  return (
    <form
      className="course-room-section-picker"
      onSubmit={(event) => {
        event.preventDefault();
        if (selected !== currentSection) onOpen(selected);
      }}
    >
      <Field id="course-room-section-select" label={t("workspaceSection")}>
        <select
          value={selected}
          onChange={(event) => setPicked(event.target.value)}
        >
          {groups.map(({ label, sections }) => (
            <optgroup key={label} label={label}>
              {sections.map(({ id, label }) => (
                <option key={id} value={id}>
                  {label}
                </option>
              ))}
            </optgroup>
          ))}
        </select>
      </Field>
      <Button
        type="submit"
        variant="secondary"
        aria-label={t("workspaceOpenSection")}
        disabled={selected === currentSection}
      >
        {t("workspaceOpenSectionShort")}
      </Button>
    </form>
  );
}

function CourseRoomNavigation({
  groups,
  currentSection,
  children,
}: {
  groups: RoomGroup[];
  currentSection: string;
  children?: ReactNode;
}) {
  const { t } = useTranslation("learning");
  const location = useLocation();
  const navigate = useNavigate();
  return (
    <nav
      id="course-room-navigation"
      className="course-room-navigation"
      aria-label={t("workspaceNavigation")}
    >
      <div className="course-room-mobile-navigation">
        <CourseRoomSectionPicker
          key={`${location.key}:${currentSection}`}
          groups={groups}
          currentSection={currentSection}
          onOpen={(section) =>
            void navigate({
              pathname: location.pathname,
              search: location.search,
              hash: "#" + section,
            })
          }
        />
        {children}
      </div>
      <div className="course-room-desktop-navigation">
        {groups.map(({ label, tone, sections }) => (
          <div
            key={label}
            className="course-room-nav-group"
            data-tone={tone}
            role="group"
            aria-label={label}
          >
            <p>{label}</p>
            <ul>
              {sections.map(({ id, label }) => (
                <li key={id}>
                  <Link
                    className="navigation-tile"
                    to={{
                      pathname: location.pathname,
                      search: location.search,
                      hash: "#" + id,
                    }}
                    aria-current={
                      id === currentSection ? "location" : undefined
                    }
                  >
                    {label}
                  </Link>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </nav>
  );
}

function CourseWorkspaceLayout({
  course,
  actor,
  now,
  refreshing,
  refresh,
  academy,
}: WorkProps & {
  now: number;
  refreshing: boolean;
  refresh: () => void;
  academy?: "active" | "grace";
}) {
  const { t, i18n } = useTranslation("learning");
  const location = useLocation();
  const learner = course.access.learner;
  const editor = course.access.staff || course.access.client;
  const canEdit = academy !== "grace";
  const internal = __PORTAL_INTERNAL_EDITION__ && !academy;
  const queryClient = useQueryClient();
  const online = useOnline();
  const canScheduleExam = course.exams.can_edit && canEdit;
  const examRevision =
    location.hash === (academy ? "#course-learning" : "#course-exam-results")
      ? parseTextExamRevision(
          new URLSearchParams(location.search).get("textExamRevision"),
        )
      : undefined;
  const hasTextExam = internal && (course.access.staff || learner);
  const canAuthorTextExam =
    hasTextExam && (course.access.manager || course.access.teacher) && canEdit;
  const hasExamPaper = course.exams.documents.length > 0;
  const examAccess =
    Boolean(academy) ||
    canScheduleExam ||
    course.exams.required ||
    hasExamPaper ||
    location.hash === "#course-exam" ||
    location.hash === "#course-evaluations" ||
    location.hash === "#course-exam-results";
  const hasActivities = learner || editor;
  const hasEvaluations = course.lms_enabled && course.ended && hasActivities;
  const needsExamDetails =
    location.hash === "#course-exam" ||
    location.hash === "#course-exam-results" ||
    (location.hash === "#course-evaluations" && !hasEvaluations);
  const readExam = course.lms_enabled && online && examAccess;
  const examState = useQuery({
    ...timedExamQuery(actor, course.id),
    enabled: readExam && needsExamDetails,
  });
  const examNavigation = useQuery({
    ...timedExamNavigationQuery(actor, course.id),
    enabled: readExam && !needsExamDetails,
  });
  const exam = examState.isError ? null : examState.data;
  const activeExamRead = needsExamDetails ? examState : examNavigation;
  // Retain the section link while its corresponding read starts. A confirmed
  // denial or empty result supersedes the earlier navigation state.
  const navigationExam = activeExamRead.isError
    ? null
    : activeExamRead.isSuccess
      ? activeExamRead.data
      : needsExamDetails
        ? examNavigation.data
        : exam;
  const examHasRows = navigationExam
    ? "rows" in navigationExam
      ? navigationExam.rows.length > 0
      : navigationExam.has_rows
    : false;
  const examObservation =
    !examAccess || !course.lms_enabled || activeExamRead.isPending
      ? undefined
      : activeExamRead.isError
        ? "error"
        : !navigationExam
          ? "none"
          : navigationExam.open
            ? "open"
            : "closed";
  const observedExam = useRef<{
    actor: string;
    course: string;
    state: string;
  } | null>(null);
  useEffect(() => {
    if (!learner || !online || examObservation === undefined) return;
    if (
      observedExam.current?.actor === actor &&
      observedExam.current.course === course.id &&
      observedExam.current.state === examObservation
    )
      return;
    observedExam.current = { actor, course: course.id, state: examObservation };
    void queryClient.invalidateQueries({
      queryKey: courseWorkspaceKey(actor, course.id),
    });
  }, [actor, course.id, examObservation, learner, online, queryClient]);
  const hasPdfExam = academy
    ? Boolean(
        navigationExam ||
        course.exams.required ||
        course.exams.can_edit ||
        editor,
      )
    : Boolean(canScheduleExam || navigationExam || hasExamPaper);
  const examVisible =
    hasPdfExam || canAuthorTextExam || (learner && hasTextExam);
  const hasSubmissions = course.lms_enabled && hasActivities;
  // A company arriving from the LMS results link keeps that exact section
  // through loading and release. A grader or an individual learner follows
  // the existing assessment controls for their own course role.
  const companyResults =
    course.access.client && !course.access.staff && !learner;
  const showCompanyResults =
    companyResults &&
    (course.exams.required || location.hash === "#course-exam-results");
  const hasExamGrades = Boolean(
    navigationExam?.required &&
    (navigationExam.published ||
      (!companyResults && (navigationExam.can_grade || examHasRows))),
  );
  const hasExamResults = hasExamGrades || hasTextExam || showCompanyResults;
  const canMarkExams = course.access.staff && !learner && canEdit;
  const examResultsLabel = t(
    canMarkExams ? "workspaceExamReview" : "workspaceResults",
  );
  const examResultsLink = t(
    canMarkExams ? "workspaceExamMarking" : "workspaceExamResults",
  );
  const hasRegister =
    (course.access.manager || course.access.teacher || course.access.client) &&
    course.sessions.length > 0;
  const ownAttendance = !hasRegister && learner && course.sessions.length > 0;
  const hasLessonLog = internal && hasRegister;
  const hasReadiness =
    internal &&
    !course.ended &&
    (course.access.manager || course.access.teacher || course.access.client);
  const hasStatistics =
    internal && (course.access.manager || course.access.client);
  const viewClasses = editor || learner;
  const viewInstructors =
    internal || (academy === "active" && course.access.manager);
  const hasCloseout =
    __PORTAL_INTERNAL_EDITION__ &&
    !academy &&
    course.ended &&
    course.lms_enabled &&
    course.access.manager;
  const canManageEnrolments =
    canEdit && (course.access.manager || course.access.client);
  const hasCurriculum =
    course.lms_enabled && (learner || (canEdit && course.access.staff));
  const hasGradebook = course.lms_enabled && (learner || course.access.staff);
  const hasPortfolioShares = course.lms_enabled && course.access.teacher;
  const hasLti = course.lms_enabled && (course.access.staff || learner);
  const groups = [
    {
      label: t("workspaceCourseGroup"),
      tone: "blue",
      sections: [
        ["course-overview", t("courseOverview"), true],
        ["course-schedule", t("workspaceSchedule"), true],
        [
          "course-register",
          t(ownAttendance ? "myAttendance" : "workspaceRegister"),
          hasRegister || ownAttendance,
        ],
        ["course-lesson-log", t("workspaceLessonLog"), hasLessonLog],
        ["course-curriculum", t("curriculum"), hasCurriculum],
        ["course-materials", t("workspaceMaterials"), true],
        ["course-chat", t("courseChat"), true],
        ["course-lti", t("ltiTools"), hasLti],
      ],
    },
    {
      label: t("workspaceAssessmentGroup"),
      tone: "violet",
      sections: [
        ["course-learning", t("workspaceActivities"), hasActivities],
        ["course-submissions", t("submissions"), hasSubmissions],
        [
          "course-exam",
          t(
            canScheduleExam || canAuthorTextExam
              ? "workspaceExamSetup"
              : "workspaceExam",
          ),
          examVisible,
        ],
        ["course-gradebook", t("gradebookTitle"), hasGradebook],
        ["course-weighted-gradebook", t("weightedTab"), hasGradebook],
        ["course-portfolio", t("portfolioShared"), hasPortfolioShares],
        ["course-exam-results", examResultsLabel, hasExamResults],
        ["course-evaluations", t("evaluations"), hasEvaluations],
      ],
    },
    {
      label: t("workspaceManagementGroup"),
      tone: "mint",
      sections: [
        ["course-enrolments", t("workspaceEnrolments"), canManageEnrolments],
        ["course-participants", t("workspaceParticipants"), editor],
        ["course-classes", t("courseClassHeading"), viewClasses],
        ["course-instructors", t("workspaceInstructors"), viewInstructors],
        ["course-readiness", t("courseReadiness"), hasReadiness],
        ["course-statistics", t("courseStatistics"), hasStatistics],
        ["course-closeout", t("courseCloseout"), hasCloseout],
      ],
    },
  ] as const;
  const visibleGroups = groups
    .map(({ label, tone, sections }) => ({
      label,
      tone,
      sections: sections
        .filter(([, , visible]) => visible)
        .map(([id, label]) => ({ id, label })),
    }))
    .filter(({ sections }) => sections.length > 0);
  // Retain bookmarks that pointed to the old combined evaluations panel.
  const legacyExamResults =
    location.hash === "#course-evaluations" &&
    !hasEvaluations &&
    hasExamResults;
  const requested = legacyExamResults
    ? "course-exam-results"
    : courseSectionFromHash(location.hash);
  const currentSection =
    visibleGroups
      .flatMap(({ sections }) => sections)
      .find(({ id }) => id === requested)?.id ?? "course-overview";
  // A company bookmark can point to an exam that the course no longer offers.
  const unavailableCompanyExam =
    internal &&
    course.access.client &&
    !hasTextExam &&
    !examVisible &&
    location.hash === "#course-exam";
  const deepLinkTarget = unavailableCompanyExam
    ? "course-exam"
    : location.hash === "#teaching-preparation"
      ? "teaching-preparation"
      : currentSection;
  useCourseSectionScroll(currentSection, deepLinkTarget, legacyExamResults);
  const visited = useVisitedCourseSections(currentSection);
  const sectionClass = (id: string) =>
    id === currentSection
      ? "course-room-section"
      : "course-room-section course-room-section-inactive";
  const [sessionClock, setSessionClock] = useState(Date.now);
  const sessionNow = Math.max(now, sessionClock);
  const schedule = useMemo(
    () =>
      course.sessions
        .map((session) => ({
          session,
          start: Date.parse(session.starts_at),
          end: Date.parse(session.ends_at),
        }))
        .filter(
          ({ start, end }) =>
            Number.isFinite(start) && Number.isFinite(end) && end > start,
        )
        .sort((first, second) => first.start - second.start),
    [course.sessions],
  );
  const next = schedule.find(({ end }) => end > sessionNow);
  const nextChange = next
    ? next.start > sessionNow
      ? next.start
      : next.end
    : Infinity;
  useDeadlineClock(nextChange, setSessionClock);
  const classroom = courseClassroom(course);
  const pageTarget = academy ? "/learning" : "/lms";
  const showManagementActions = internal && !learner && editor;

  const examDocuments = (
    <CourseExams
      key={`${actor}:${course.id}:${course.exams.version ?? course.exams.required}`}
      course={course}
      examTitle={exam?.title}
      examPaperOpen={examState.isSuccess ? exam?.open : false}
      actor={actor}
      academy={academy}
    />
  );
  const pdfExam = hasPdfExam && (
    <div className="course-room-section">
      {canScheduleExam && (
        <ExamSchedule
          actor={actor}
          run={course.id}
          zone={course.time_zone}
          exam={exam}
          ready={examState.isSuccess}
        />
      )}
      {examState.isError ? (
        <ErrorState retry={() => void examState.refetch()} />
      ) : examState.isPending ? (
        <Loading />
      ) : (
        <>
          {canEdit && exam?.can_set_extra_time && (
            <ExamTimeAllowance actor={actor} run={course.id} exam={exam} />
          )}
          {learner && exam?.required && (
            <LearnerExam
              key={course.id}
              actor={actor}
              run={course.id}
              zone={course.time_zone}
              exam={exam}
              now={now}
            />
          )}
          {!academy && examDocuments}
          {hasExamResults && (
            <Button asChild variant="secondary">
              <Link
                to={{ search: location.search, hash: "#course-exam-results" }}
              >
                {examResultsLink}
              </Link>
            </Button>
          )}
        </>
      )}
      {academy && examDocuments}
    </div>
  );

  return (
    <div className="course-room">
      <div className="course-room-toolbar">
        <Button asChild variant="ghost">
          <Link to={pageTarget}>
            <ChevronLeft size={18} aria-hidden="true" />
            {t(academy ? "back" : "lmsCourses")}
          </Link>
        </Button>
        <Button variant="secondary" onClick={refresh} disabled={refreshing}>
          {t("refresh")}
        </Button>
      </div>
      <header className="course-room-header">
        <div className="course-room-title">
          <h1>{course.title}</h1>
          <div className="course-room-meta">
            <span>
              <Clock size={17} aria-hidden="true" />
              {course.time_zone}
            </span>
            <span>
              {t(
                course.delivery_type === "online"
                  ? "workspaceOnline"
                  : "workspaceOnSite",
              )}
            </span>
          </div>
        </div>
        {next && (
          <div className="course-room-next">
            <CalendarDays size={22} aria-hidden="true" />
            <div>
              <span>
                {t(
                  next.start <= sessionNow
                    ? "workspaceInSession"
                    : "workspaceNextSession",
                )}
              </span>
              <strong>
                {dateTime(
                  next.session.starts_at,
                  i18n.language,
                  course.time_zone,
                )}
              </strong>
            </div>
          </div>
        )}
        {classroom && learner && !course.ended && (
          <Button asChild>
            <a href={classroom} target="_blank" rel="noopener noreferrer">
              <Video size={18} aria-hidden="true" />
              {t("joinClassroom")}
            </a>
          </Button>
        )}
      </header>
      <div className="page-actions course-room-actions">
        {showManagementActions && (
          <Button asChild variant="secondary">
            <Link to={`/courses?run=${course.id}`}>{t("manageCourse")}</Link>
          </Button>
        )}
        <CourseJsonViewButton run={course.id} />
      </div>
      <div className="course-room-layout">
        <CourseRoomNavigation
          groups={visibleGroups}
          currentSection={currentSection}
        >
          {currentSection === "course-overview" &&
            (learner || (hasRegister && !showManagementActions)) && (
              <Link
                className="navigation-tile"
                to={{
                  search: location.search,
                  hash: learner ? "#course-materials" : "#course-register",
                }}
              >
                {t(learner ? "workspaceMaterials" : "workspaceRegister")}
              </Link>
            )}
        </CourseRoomNavigation>
        <div className="course-room-content">
          {unavailableCompanyExam && (
            <section
              id="course-exam"
              className="panel course-workspace-anchor"
              tabIndex={-1}
              aria-labelledby="course-exam-unavailable-heading"
            >
              <h2 id="course-exam-unavailable-heading">{t("workspaceExam")}</h2>
              {examState.isPending ? (
                <Loading />
              ) : examState.isError ? (
                <ErrorState retry={() => void examState.refetch()} />
              ) : (
                <>
                  <Notice>{t("workspaceExamUnavailable")}</Notice>
                  <Button asChild variant="secondary">
                    <Link
                      to={{ search: location.search, hash: "#course-overview" }}
                    >
                      {t("courseOverview")}
                    </Link>
                  </Button>
                </>
              )}
            </section>
          )}
          <div
            className={sectionClass("course-overview")}
            id="course-overview"
            tabIndex={-1}
          >
            {course.access.teacher && (
              <CourseTeachingChecklist course={course} classroom={classroom} />
            )}
            <CourseBasics course={course} actor={actor} internal={internal} />
            {__PORTAL_INTERNAL_EDITION__ &&
              !academy &&
              course.access.client &&
              course.ended &&
              Boolean(course.repeat_request?.sessions.length) && (
                <RepeatBooking
                  key={course.repeat_request?.id}
                  course={course}
                  actor={actor}
                />
              )}
            <CourseWelcomeContent
              key={`welcome:${actor}:${course.id}`}
              actor={actor}
              courseId={course.id}
              zone={course.time_zone}
              canEdit={canEdit && editor}
              canProtect={course.access.manager || course.access.client}
              resources={course.resources}
            />
            {academy && course.access.manager && (
              <AcademyPlanningControls
                courseId={course.id}
                actor={actor}
                academy={academy}
              />
            )}
            <CourseContact
              key={`${actor}:${course.id}`}
              course={course}
              actor={actor}
              url={classroom}
              canEditContact={
                !academy &&
                course.access.manager &&
                course.lms_enabled !== false
              }
              canEditMeeting={canEdit && course.meeting_link?.can_edit === true}
            />
            {editor && (
              <Preparation course={course} actor={actor} academy={academy} />
            )}
            {academy && editor && !hasRegister && (
              <CourseParticipationReport key={course.id} courseId={course.id} />
            )}
            {learner && (
              <CourseWithdrawal
                key={academy ?? "internal"}
                course={course}
                actor={actor}
                academy={academy}
              />
            )}
          </div>
          {visited("course-schedule") && (
            <div
              className={sectionClass("course-schedule")}
              id="course-schedule"
              tabIndex={-1}
            >
              <CourseSchedule course={course} writable={canEdit} />
            </div>
          )}
          {editor && (
            <div
              className={sectionClass("course-participants")}
              id="course-participants"
              hidden={currentSection !== "course-participants"}
              tabIndex={-1}
            >
              <CourseParticipants
                course={course}
                canManageEnrolments={canManageEnrolments}
                seeRegister={hasRegister}
              />
            </div>
          )}
          {viewClasses && visited("course-classes") && (
            <div
              className={sectionClass("course-classes")}
              id="course-classes"
              hidden={currentSection !== "course-classes"}
              tabIndex={-1}
            >
              <CourseClasses
                key={`classes:${actor}:${course.id}`}
                actor={actor}
                courseId={course.id}
                editor={canManageEnrolments}
                showEmpty
              />
            </div>
          )}
          {viewInstructors && visited("course-instructors") && (
            <div
              className={sectionClass("course-instructors")}
              id="course-instructors"
              hidden={currentSection !== "course-instructors"}
              tabIndex={-1}
            >
              {internal ? (
                <CourseDestinations
                  actor={actor}
                  courseId={course.id}
                  learner={learner}
                />
              ) : (
                <AcademyInstructors courseId={course.id} actor={actor} />
              )}
            </div>
          )}
          {hasCurriculum && visited("course-curriculum") && (
            <div
              className={sectionClass("course-curriculum")}
              id="course-curriculum"
              tabIndex={-1}
            >
              <CourseAuthoring
                key={`curriculum:${actor}:${course.id}`}
                actor={actor}
                courseId={course.id}
                editable={canEdit && course.access.staff}
                manager={course.access.manager}
                roster={course.roster}
                resources={course.resources}
                zone={course.time_zone}
              />
            </div>
          )}
          {hasPortfolioShares && currentSection === "course-portfolio" && (
            <div
              id="course-portfolio"
              tabIndex={-1}
              className={sectionClass("course-portfolio")}
            >
              <Suspense fallback={<Loading />}>
                <CoursePortfolio
                  key={course.id}
                  actor={actor}
                  course={course.id}
                />
              </Suspense>
            </div>
          )}
          {hasLti && currentSection === "course-lti" && (
            <div
              id="course-lti"
              tabIndex={-1}
              className={sectionClass("course-lti")}
            >
              <Suspense fallback={<Loading />}>
                <CourseLtiTools
                  key={course.id}
                  actor={actor}
                  course={course.id}
                  readOnly={!canEdit}
                />
              </Suspense>
            </div>
          )}
          {hasGradebook && currentSection === "course-weighted-gradebook" && (
            <div
              id="course-weighted-gradebook"
              tabIndex={-1}
              className={sectionClass("course-weighted-gradebook")}
            >
              <Suspense fallback={<Loading />}>
                <CourseWeightedGradebook
                  key={course.id}
                  actor={actor}
                  course={course}
                />
              </Suspense>
            </div>
          )}
          {hasGradebook && (
            <div
              className={sectionClass("course-gradebook")}
              id="course-gradebook"
              tabIndex={-1}
            >
              <CourseGradebook
                key={`${actor}:${course.id}:${course.access.staff}`}
                actor={actor}
                courseId={course.id}
                active={currentSection === "course-gradebook"}
                academy={Boolean(academy)}
                staff={course.access.staff}
                readOnly={!canEdit}
              />
            </div>
          )}
          <div
            className={sectionClass("course-materials")}
            id="course-materials"
            tabIndex={-1}
          >
            <Resources
              course={course}
              actor={actor}
              readOnly={Boolean(academy)}
              academy={academy === "active"}
              academyCanUpload={
                academy === "active" &&
                (course.access.manager ||
                  course.access.teacher ||
                  course.access.client)
              }
            />
            {currentSection === "course-materials" &&
              (course.access.staff || learner) &&
              (academy ? (
                online ? (
                  <Suspense fallback={<Loading />}>
                    <ScormMaterials
                      key={`${actor}:${course.id}:scorm`}
                      actor={actor}
                      course={course}
                      editable={course.access.staff && canEdit}
                    />
                    <CourseH5pPlayback
                      key={`${actor}:${course.id}:h5p`}
                      actor={actor}
                      course={course.id}
                    />
                  </Suspense>
                ) : (
                  <Notice>{t("submissionOnline")}</Notice>
                )
              ) : (
                <RetainedCoursePackages actor={actor} course={course} />
              ))}
          </div>
          {hasSubmissions && visited("course-submissions") && (
            <div
              className={sectionClass("course-submissions")}
              id="course-submissions"
              tabIndex={-1}
            >
              {currentSection === "course-submissions" &&
                (learner ||
                  course.access.staff ||
                  (internal && course.access.client)) &&
                (online ? (
                  <Suspense fallback={<Loading />}>
                    <CourseAssignments
                      key={`${actor}:${course.id}:assignments`}
                      actor={actor}
                      course={course.id}
                      zone={course.time_zone}
                      staff={course.access.staff}
                      client={internal && course.access.client && !learner}
                      participants={course.roster}
                      readOnly={academy === "grace"}
                    />
                  </Suspense>
                ) : (
                  <Notice>{t("submissionOnline")}</Notice>
                ))}
              <CourseSubmissions
                key={`${actor}:${course.id}`}
                actor={actor}
                courseId={course.id}
                readOnly={academy === "grace"}
              />
            </div>
          )}
          {examVisible && visited("course-exam") && (
            <div
              className={sectionClass("course-exam")}
              id="course-exam"
              tabIndex={-1}
            >
              {internal ? (
                <>
                  <h2 className="course-exam-heading">{t("workspaceExams")}</h2>
                  {(canAuthorTextExam || (learner && hasTextExam)) && (
                    <Suspense fallback={<Loading />}>
                      <CourseTextExam
                        actor={actor}
                        course={course.id}
                        zone={course.time_zone}
                        mode={learner ? "full" : "setup"}
                        active={currentSection === "course-exam"}
                        description={t(
                          canAuthorTextExam
                            ? "workspaceTextExamAuthorHelp"
                            : "workspaceTextExamHelp",
                        )}
                      />
                    </Suspense>
                  )}
                  {hasPdfExam && (
                    <CourseExamCard
                      title={t("workspacePdfExam")}
                      description={t(
                        canScheduleExam
                          ? "workspacePdfExamAuthorHelp"
                          : "workspacePdfExamHelp",
                      )}
                      initiallyOpen={
                        exam?.required === true ||
                        course.exams.required ||
                        hasExamPaper ||
                        !hasTextExam
                      }
                    >
                      {pdfExam}
                    </CourseExamCard>
                  )}
                </>
              ) : (
                pdfExam
              )}
            </div>
          )}
          {canManageEnrolments && visited("course-enrolments") && (
            <div
              className={sectionClass("course-enrolments")}
              id="course-enrolments"
              tabIndex={-1}
            >
              {academy === "active" &&
                course.lms_enabled &&
                course.access.client && (
                  <AcademyCompanyInvitation
                    key={`${actor}:${course.id}`}
                    courseId={course.id}
                  />
                )}
              <CourseEnrolmentsPanel
                course={course}
                actor={actor}
                academy={Boolean(academy)}
              />
            </div>
          )}
          {hasReadiness && currentSection === "course-readiness" && (
            <CourseReadinessSection course={course} actor={actor} />
          )}
          {hasStatistics && currentSection === "course-statistics" && (
            <CourseStatisticsSection
              course={course}
              actor={actor}
              showRegister={hasRegister}
            />
          )}
          {(hasRegister || ownAttendance) && visited("course-register") && (
            <div
              className={sectionClass("course-register")}
              id="course-register"
              tabIndex={-1}
            >
              {ownAttendance ? (
                <PersonalAttendancePanel
                  actor={actor}
                  allowSelfReport={internal}
                  course={course}
                />
              ) : (
                <AttendancePanel
                  course={course}
                  actor={actor}
                  academy={academy}
                  active={currentSection === "course-register"}
                />
              )}
              {academy && editor && (
                <CourseParticipationReport
                  key={course.id}
                  courseId={course.id}
                />
              )}
            </div>
          )}
          {hasLessonLog && currentSection === "course-lesson-log" && (
            <div
              className={sectionClass("course-lesson-log")}
              id="course-lesson-log"
              tabIndex={-1}
            >
              <CourseLessonLogSection course={course} actor={actor} />
            </div>
          )}
          {hasCloseout && currentSection === "course-closeout" && (
            <div
              className={sectionClass("course-closeout")}
              id="course-closeout"
              tabIndex={-1}
            >
              <CourseCloseout
                run={course.id}
                actor={actor}
                zone={course.time_zone}
              />
            </div>
          )}
          <div
            className={sectionClass("course-chat")}
            id="course-chat"
            tabIndex={-1}
          >
            {(currentSection === "course-chat" ||
              (!internal && visited("course-chat"))) && (
              <CourseChat
                active={currentSection === "course-chat"}
                run={course.id}
                actor={actor}
                canCreate={
                  (internal || academy === "active") && course.access.manager
                }
                showProtection={course.access.client || course.access.manager}
                readOnly={!canEdit}
              />
            )}
          </div>
          {hasActivities && (
            <div
              className={sectionClass("course-learning")}
              id="course-learning"
              tabIndex={-1}
            >
              {internal &&
                course.lms_enabled &&
                (course.access.staff || learner) &&
                currentSection === "course-learning" && (
                  <Suspense fallback={<Loading />}>
                    <CourseQuestions
                      key={course.id}
                      actor={actor}
                      course={course.id}
                    />
                  </Suspense>
                )}
              {academy && (learner || course.access.staff) && (
                <AcademyNotebook
                  key={`notebook:${actor}:${course.id}:${course.notebook?.version ?? 0}`}
                  course={course}
                  actor={actor}
                  academy={academy}
                />
              )}
              <details className="panel learning-panel">
                <summary>{t("feedback")}</summary>
                <Feedback
                  key={`feedback:${actor}:${course.id}:${course.feedback?.version ?? 0}`}
                  course={course}
                  actor={actor}
                  academy={academy}
                />
              </details>
              {(course.access.staff || (learner && course.quiz?.published)) && (
                <Quiz course={course} actor={actor} academy={academy} />
              )}
              {(course.access.staff || learner) &&
                currentSection === "course-learning" &&
                (online ? (
                  <Suspense fallback={<Loading />}>
                    <CourseCompetencies
                      course={course}
                      actor={actor}
                      editable={canEdit}
                    />
                  </Suspense>
                ) : (
                  <Notice>{t("competencyOffline")}</Notice>
                ))}
              {internal && examVisible && (
                <Button asChild variant="secondary">
                  <Link to={{ search: location.search, hash: "#course-exam" }}>
                    {t("workspaceOpenExams")}
                  </Link>
                </Button>
              )}
              {academy &&
                course.lms_enabled &&
                (course.access.staff || learner) &&
                currentSection === "course-learning" && (
                  <Suspense fallback={<Loading />}>
                    <CourseTextExam
                      key={
                        examRevision === undefined ? undefined : location.key
                      }
                      actor={actor}
                      course={course.id}
                      zone={course.time_zone}
                      initialRevision={examRevision}
                      initiallyOpen={examRevision !== undefined}
                      mode={examRevision === undefined ? "full" : "review"}
                    />
                  </Suspense>
                )}
              {(course.access.staff || learner) &&
                currentSection === "course-learning" && (
                  <Suspense fallback={<Loading />}>
                    <CoursePeerFeedback
                      course={course.id}
                      actor={actor}
                      staff={course.access.staff}
                    />
                  </Suspense>
                )}
              {course.access.manager &&
                course.lms_enabled &&
                currentSection === "course-learning" && (
                  <Suspense fallback={<Loading />}>
                    <CourseXapiExport
                      key={`xapi-export:${course.id}`}
                      actor={actor}
                      runId={course.id}
                      zone={course.time_zone}
                    />
                  </Suspense>
                )}
              {learner && (
                <Completion
                  course={course}
                  actor={actor}
                  academy={academy}
                  active={currentSection === "course-learning"}
                />
              )}
              {course.access.manager &&
                course.lms_enabled &&
                online &&
                currentSection === "course-learning" && (
                  <Suspense fallback={<Loading />}>
                    <CourseCompletionPolicyEditor
                      key={`course-completion-policy:${course.id}`}
                      actor={actor}
                      course={course.id}
                      zone={course.time_zone}
                      readOnly={!canEdit}
                    />
                  </Suspense>
                )}
              {course.access.staff &&
                course.lms_enabled &&
                currentSection === "course-learning" && (
                  <StaffCompletionRequirements
                    key={`staff-completion:${course.id}`}
                    course={course}
                    actor={actor}
                    readOnly={!canEdit}
                  />
                )}
              {academy && editor && (
                <AcademyCompletionRegister
                  key={`academy-completion:${course.id}`}
                  course={course}
                  actor={actor}
                  academy={academy}
                />
              )}
            </div>
          )}
          {hasExamResults && visited("course-exam-results") && (
            <div
              className={sectionClass("course-exam-results")}
              id="course-exam-results"
              hidden={currentSection !== "course-exam-results"}
              tabIndex={-1}
            >
              <h2 className="course-exam-heading">{examResultsLabel}</h2>
              {hasTextExam && (
                <Suspense fallback={<Loading />}>
                  <CourseTextExam
                    key={examRevision === undefined ? undefined : location.key}
                    actor={actor}
                    course={course.id}
                    zone={course.time_zone}
                    mode="review"
                    initialRevision={examRevision}
                    active={currentSection === "course-exam-results"}
                    initiallyOpen={
                      currentSection === "course-exam-results" &&
                      (!hasExamGrades || examRevision !== undefined)
                    }
                    description={t(
                      learner
                        ? "workspaceTextExamResultsHelp"
                        : "workspaceTextExamReviewHelp",
                    )}
                  />
                </Suspense>
              )}
              {hasExamGrades &&
                exam &&
                (learner ? (
                  <PublishedExamResults actor={actor} run={course.id} />
                ) : (
                  <ExamGrades actor={actor} run={course.id} exam={exam} />
                ))}
              {hasExamGrades &&
                !exam &&
                examState.isPending &&
                !showCompanyResults && <Loading />}
              {showCompanyResults && (!hasExamGrades || !exam) && (
                <section className="panel learning-panel">
                  {examState.isPending ? (
                    <Loading />
                  ) : examState.isError ? (
                    <ErrorState retry={() => void examState.refetch()} />
                  ) : (
                    <p className="muted" role="status">
                      {t(
                        course.exams.required || exam?.required
                          ? "workspaceExamResultsPending"
                          : "workspaceExamUnavailable",
                      )}
                    </p>
                  )}
                </section>
              )}
            </div>
          )}
          {hasEvaluations && visited("course-evaluations") && (
            <div
              className={sectionClass("course-evaluations")}
              id="course-evaluations"
              tabIndex={-1}
            >
              {hasExamResults ? (
                <Button asChild variant="secondary">
                  <Link
                    to={{
                      search: location.search,
                      hash: "#course-exam-results",
                    }}
                  >
                    {examResultsLink}
                  </Link>
                </Button>
              ) : null}
              <CourseEvaluations
                actor={actor}
                courseId={course.id}
                readOnly={!canEdit}
              />
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function ScormMaterials({
  actor,
  course,
  editable,
}: {
  actor: string;
  course: CourseWorkspace;
  editable: boolean;
}) {
  return (
    <>
      {editable && (
        <ScormPackageReview
          actor={actor}
          course={course.id}
          allowRuntime={course.lms_enabled}
        />
      )}
      <CourseScormPlayer actor={actor} course={course.id} />
    </>
  );
}

/** Load the existing course-scoped package catalogues without offering imports. */
function RetainedCoursePackages({ actor, course }: WorkProps) {
  return (
    <Suspense fallback={null}>
      <CourseScormPlayer actor={actor} course={course.id} existingOnly />
      <CourseH5pPlayback actor={actor} course={course.id} existingOnly />
    </Suspense>
  );
}

function AcademyPlanningControls({
  courseId,
  actor,
  academy,
}: {
  courseId: string;
  actor: string;
  academy: "active" | "grace";
}) {
  const online = useOnline();
  const startSeriesOpen =
    new URLSearchParams(useLocation().search).get("editSeries") === "1";
  const readOnly = academy === "grace";
  return (
    <>
      {online && (
        <Suspense fallback={null}>
          <CourseSeriesRevision
            key={actor + ":" + courseId}
            actor={actor}
            courseId={courseId}
            readOnly={readOnly}
            startOpen={startSeriesOpen}
          />
        </Suspense>
      )}
      <AcademyCoursePublication
        courseId={courseId}
        actor={actor}
        readOnly={readOnly}
      />
    </>
  );
}

/** Standard access loads the shared course content and permitted operational views. */
function StandardCourseWorkspace({
  course,
  internal,
  actor,
  academy,
}: {
  course: CourseWorkspace;
  internal: boolean;
  actor: string;
  academy?: "active" | "grace";
}) {
  const { t } = useTranslation("learning");
  const { hash } = useLocation();
  const writable = academy !== "grace";
  const canManageEnrolments =
    writable && (course.access.manager || course.access.client);
  const hasRegister =
    course.sessions.length > 0 &&
    (course.access.manager || course.access.teacher || course.access.client);
  const ownAttendance =
    !hasRegister && course.access.learner && course.sessions.length > 0;
  const hasLti = course.access.staff || course.access.learner;
  const hasClass =
    course.access.manager || course.access.client || course.access.teacher;
  const hasReadiness = internal && !course.ended && hasClass;
  const hasStatistics =
    internal && (course.access.manager || course.access.client);
  const groups = [
    {
      label: t("workspaceCourseGroup"),
      tone: "blue",
      sections: [
        ["course-overview", "courseOverview", true],
        ["course-schedule", "workspaceSchedule", true],
        [
          "course-register",
          ownAttendance ? "myAttendance" : "workspaceRegister",
          hasRegister || ownAttendance,
        ],
        ["course-lesson-log", "workspaceLessonLog", internal && hasRegister],
        ["course-materials", "workspaceMaterials", true],
        ["course-lti", "ltiTools", hasLti],
      ],
    },
    {
      label: t("workspaceManagementGroup"),
      tone: "mint",
      sections: [
        ["course-readiness", "courseReadiness", hasReadiness],
        ["course-statistics", "courseStatistics", hasStatistics],
        ["course-classes", "courseClassHeading", hasClass],
        [
          "course-participants",
          "workspaceParticipants",
          canManageEnrolments || hasRegister,
        ],
        ["course-enrolments", "workspaceEnrolments", canManageEnrolments],
        [
          "course-instructors",
          "workspaceInstructors",
          Boolean(academy && course.access.manager && writable),
        ],
      ],
    },
  ] as const;
  const visibleGroups = groups
    .map(({ label, tone, sections }) => ({
      label,
      tone,
      sections: sections
        .filter(([, , visible]) => visible)
        .map(([id, key]) => ({ id, label: t(key) })),
    }))
    .filter(({ sections }) => sections.length > 0);
  const currentSection =
    visibleGroups
      .flatMap(({ sections }) => sections)
      .find(({ id }) => courseSectionFromHash(hash) === id)?.id ??
    "course-overview";
  const visited = useVisitedCourseSections(currentSection);
  useCourseSectionScroll(currentSection);
  // Keep the installed Academy's existing stacked route and honor old internal
  // curriculum bookmarks independently of the visible Standard section links.
  const sectionHidden = (id: string) => internal && id !== currentSection;
  const [scormOpen, setScormOpen] = useState(false);
  const [h5pOpen, setH5pOpen] = useState(false);
  const [ltiOpen, setLtiOpen] = useState(false);
  return (
    <div className="section-stack">
      <PageHeading
        title={course.title}
        description={course.time_zone}
        action={
          <div className="page-actions course-room-actions">
            <Button asChild variant="secondary">
              <Link to={academy ? "/learning" : "/lms"}>
                {t(academy ? "back" : "lmsCourses")}
              </Link>
            </Button>
            {internal && course.access.manager && (
              <Button asChild variant="secondary">
                <Link to={`/courses?run=${course.id}`}>
                  {t("manageCourse")}
                </Link>
              </Button>
            )}
            <CourseJsonViewButton run={course.id} />
          </div>
        }
      />
      {course.learner_status && (
        <Notice>
          {t(
            course.learner_status === "completed"
              ? "standardCourseCompleted"
              : "standardCourseInProgress",
          )}
        </Notice>
      )}
      {internal && (
        <div className="standard-room-navigation">
          <CourseRoomNavigation
            groups={visibleGroups}
            currentSection={currentSection}
          />
        </div>
      )}
      <div
        id="course-overview"
        className="course-workspace-anchor"
        tabIndex={-1}
        hidden={sectionHidden("course-overview")}
      >
        <CourseBasics
          course={course}
          actor={actor}
          internal={internal ?? false}
        />
        {internal &&
          (course.contact ||
            course.meeting_link ||
            courseClassroom(course)) && (
            <CourseContact
              course={course}
              actor={actor}
              url={courseClassroom(course)}
              canEditContact={false}
              canEditMeeting={
                writable && course.meeting_link?.can_edit === true
              }
            />
          )}
        {academy && course.access.manager && (
          <AcademyPlanningControls
            courseId={course.id}
            actor={actor}
            academy={academy}
          />
        )}
      </div>
      {(!internal || visited("course-schedule")) && (
        <div
          id="course-schedule"
          className="course-workspace-anchor"
          tabIndex={-1}
          hidden={sectionHidden("course-schedule")}
        >
          <CourseSchedule course={course} writable={writable} />
        </div>
      )}
      {(canManageEnrolments || hasRegister) && (
        <div
          id="course-participants"
          className="course-workspace-anchor"
          tabIndex={-1}
          hidden={sectionHidden("course-participants")}
        >
          <CourseParticipants
            course={course}
            canManageEnrolments={canManageEnrolments}
            seeRegister={hasRegister}
          />
        </div>
      )}
      {hasClass && (!internal || visited("course-classes")) && (
        <div
          id="course-classes"
          className="course-workspace-anchor"
          tabIndex={-1}
          hidden={sectionHidden("course-classes")}
        >
          <CourseClasses
            actor={actor}
            courseId={course.id}
            editor={canManageEnrolments}
            showEmpty={internal}
          />
        </div>
      )}
      {academy && course.access.manager && writable && (
        <div
          id="course-instructors"
          className="course-workspace-anchor"
          tabIndex={-1}
          hidden={sectionHidden("course-instructors")}
        >
          <AcademyInstructors courseId={course.id} actor={actor} />
        </div>
      )}
      <div
        id="course-materials"
        className="course-workspace-anchor"
        tabIndex={-1}
        hidden={sectionHidden("course-materials")}
      >
        <Resources
          course={course}
          actor={actor}
          readOnly={Boolean(academy)}
          academy={academy === "active"}
          academyCanUpload={
            academy === "active" &&
            (course.access.manager ||
              course.access.teacher ||
              course.access.client)
          }
        />
        {academy && (course.access.staff || course.access.learner) && (
          <details onToggle={(event) => setScormOpen(event.currentTarget.open)}>
            <summary>{t("standardScormMaterials")}</summary>
            {scormOpen && (
              <Suspense fallback={<Loading />}>
                <ScormMaterials
                  key={course.id}
                  actor={actor}
                  course={course}
                  editable={writable && course.access.staff}
                />
              </Suspense>
            )}
          </details>
        )}
        {academy && (course.access.staff || course.access.learner) && (
          <details onToggle={(event) => setH5pOpen(event.currentTarget.open)}>
            <summary>{t("standardH5pMaterials")}</summary>
            {h5pOpen && (
              <Suspense fallback={<Loading />}>
                <CourseH5pPlayback
                  key={course.id}
                  actor={actor}
                  course={course.id}
                  allowAssessment={false}
                />
              </Suspense>
            )}
          </details>
        )}
        {!academy &&
          currentSection === "course-materials" &&
          (course.access.staff || course.access.learner) && (
            <RetainedCoursePackages actor={actor} course={course} />
          )}
      </div>
      {hasLti && (
        <div
          id="course-lti"
          className="course-workspace-anchor"
          tabIndex={-1}
          hidden={sectionHidden("course-lti")}
        >
          {internal ? (
            currentSection === "course-lti" && (
              <Suspense fallback={<Loading />}>
                <CourseLtiTools
                  key={course.id}
                  actor={actor}
                  course={course.id}
                  allowAdvantage={false}
                  readOnly={!writable}
                />
              </Suspense>
            )
          ) : (
            <details onToggle={(event) => setLtiOpen(event.currentTarget.open)}>
              <summary>{t("ltiTools")}</summary>
              {ltiOpen && (
                <Suspense fallback={<Loading />}>
                  <CourseLtiTools
                    key={course.id}
                    actor={actor}
                    course={course.id}
                    allowAdvantage={false}
                    readOnly={!writable}
                  />
                </Suspense>
              )}
            </details>
          )}
        </div>
      )}
      {(academy || hash === "#course-curriculum") &&
        (course.access.staff || course.access.learner) && (
          <div
            id="course-curriculum"
            className="course-workspace-anchor"
            tabIndex={-1}
          >
            <CourseAuthoring
              actor={actor}
              courseId={course.id}
              editable={Boolean(academy && writable && course.access.staff)}
              manager={course.access.manager}
              roster={course.roster}
              resources={course.resources}
              zone={course.time_zone}
            />
          </div>
        )}
      {canManageEnrolments && (!internal || visited("course-enrolments")) && (
        <div
          id="course-enrolments"
          className="course-workspace-anchor"
          tabIndex={-1}
          hidden={sectionHidden("course-enrolments")}
        >
          {academy === "active" && course.access.client && (
            <AcademyCompanyInvitation
              key={actor + ":" + course.id}
              courseId={course.id}
            />
          )}
          <CourseEnrolmentsPanel
            course={course}
            actor={actor}
            academy={Boolean(academy)}
          />
        </div>
      )}
      {course.access.learner && (
        <CourseWithdrawal course={course} actor={actor} academy={academy} />
      )}
      {hasReadiness && currentSection === "course-readiness" && (
        <CourseReadinessSection course={course} actor={actor} />
      )}
      {hasStatistics && currentSection === "course-statistics" && (
        <CourseStatisticsSection
          course={course}
          actor={actor}
          showRegister={hasRegister}
        />
      )}
      {(hasRegister || ownAttendance) &&
        (!internal || visited("course-register")) && (
          <div
            id="course-register"
            className="course-workspace-anchor"
            tabIndex={-1}
            hidden={sectionHidden("course-register")}
          >
            {ownAttendance ? (
              <PersonalAttendancePanel actor={actor} course={course} />
            ) : (
              <AttendancePanel
                course={course}
                actor={actor}
                academy={academy}
                active={!sectionHidden("course-register")}
              />
            )}
          </div>
        )}
      {internal && hasRegister && currentSection === "course-lesson-log" && (
        <div
          id="course-lesson-log"
          className="course-workspace-anchor"
          tabIndex={-1}
        >
          <CourseLessonLogSection course={course} actor={actor} />
        </div>
      )}
    </div>
  );
}

/** Remount protected content on reconnect. Keep unsaved curriculum edits only in the same actor/course route. */
export function CourseWorkspacePage({
  academy,
}: {
  academy?: "active" | "grace";
}) {
  const { id } = useParams();
  const actor = useAuth().session!.user.id;
  const retainedDraft = useContext(ClearCourseDraftContext);
  const workspace = <CourseWorkspaceConnection academy={academy} />;
  return retainedDraft ? (
    workspace
  ) : (
    <CourseDraftSession scope={actor + ":" + id}>
      {workspace}
    </CourseDraftSession>
  );
}

function CourseWorkspaceConnection({
  academy,
}: {
  academy?: "active" | "grace";
}) {
  const { t } = useTranslation("learning");
  const online = useOnline();
  return (
    <InternalLmsRoute academy={Boolean(academy)}>
      {online ? (
        <ConnectedCourseWorkspace academy={academy} />
      ) : (
        <Notice>{t("workspaceOffline")}</Notice>
      )}
    </InternalLmsRoute>
  );
}

function ConnectedCourseWorkspace({
  academy,
}: {
  academy?: "active" | "grace";
}) {
  const { id = "" } = useParams();
  const actor = useAuth().session!.user.id;
  const { t } = useTranslation("learning");
  const query = useQuery({
    ...courseWorkspaceQuery(actor, id),
    staleTime: 0,
    refetchOnMount: "always",
    refetchInterval: 10_000,
  });
  const clearDraft = useContext(ClearCourseDraftContext);
  const premiumDenied = query.error?.message?.includes(
    "company_premium_lms_off",
  );
  const permissionDenied = isDatabasePermissionDenied(query.error);
  const revoked =
    premiumDenied ||
    permissionDenied ||
    (query.isSuccess && (!query.data.access.staff || academy === "grace"));
  useEffect(() => {
    if (query.isFetchedAfterMount && revoked) clearDraft?.();
  }, [clearDraft, query.isFetchedAfterMount, revoked]);

  if (query.isPending || !query.isFetchedAfterMount) return <Loading />;
  if (premiumDenied) {
    return (
      <section className="panel">
        <PageHeading title={t("workspaceDisabledTitle")} />
        <Notice>{t("premiumOff")}</Notice>
        <Button asChild variant="secondary">
          <Link to={academy ? "/learning" : "/lms"}>
            {t(academy ? "back" : "lmsCourses")}
          </Link>
        </Button>
      </section>
    );
  }
  if (query.isError && permissionDenied) return <PageNotFound />;
  if (query.isError) return <ErrorState retry={() => void query.refetch()} />;
  if (!query.data.lms_enabled)
    return (
      <StandardCourseWorkspace
        key={actor + ":" + id}
        course={query.data}
        actor={actor}
        internal={__PORTAL_INTERNAL_EDITION__ && !academy}
        academy={academy}
      />
    );
  return (
    <CourseWorkspaceLayout
      key={actor + ":" + id}
      course={query.data}
      actor={actor}
      now={query.dataUpdatedAt}
      refreshing={query.isFetching}
      refresh={() => void query.refetch()}
      academy={academy}
    />
  );
}
