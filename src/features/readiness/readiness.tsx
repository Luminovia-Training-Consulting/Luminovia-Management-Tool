/** Course preparation derives status from scoped server records; the browser edits requirements and receipts, never an authoritative readiness percentage. Components render pending, denied and committed outcomes separately and preserve reviewed form state. */
import { useRequestKey } from "../../lib/request-key";
import {
  useEffect,
  useId,
  useRef,
  useState,
  useMemo,
  type PointerEvent,
} from "react";
import {
  Link,
  useLocation,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  CircleAlert,
  ClipboardCheck,
  RefreshCw,
} from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { hasCourseJsonTransferRole } from "../auth/internal-capabilities";
import "../operations/course-json-transfer-i18n";
import { portalInternalEdition } from "../../lib/installation-brand";
import { userRolesQuery } from "../../lib/queries";
import { DocumentAttachment } from "../files/document-attachment";
import {
  courseWorkspaceEntitlementQuery,
  courseWorkspaceNavigationQuery,
} from "../learning/api";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { useOnline } from "../../lib/online";
import { dateTime, zonedInstantForEdit } from "../../lib/dates";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ProgressRing } from "../../components/progress-ring";
import { courseCardAccents } from "../../components/course-card-accent";
import "../../components/course-card.css";
import { ResultFilter } from "../../components/result-filter";
import { MoreActions } from "../../components/more-actions";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
  TextLink,
} from "../../components/common";
import {
  markCourseDayPrepared,
  completeReadinessTask,
  acknowledgeCourseInstructions,
  confirmCourseSessions,
  confirmCourseWithoutExam,
  setCourseAccessPrepared,
  type CourseReadiness,
  meetingHref,
  readinessQuery,
  type ReadinessTask,
  refreshReadiness,
  readinessOverviewQuery,
  saveReadinessSettings,
  saveReadinessTask,
} from "./api";
import {
  isCourseStartCheck,
  readinessSettingsInputSchema,
  readinessTaskInputSchema,
  type ReadinessOverviewItem,
} from "./schema";
import "./i18n";
import { CourseStartPanel } from "./course-start";
import { TeachingOutlinePreparation } from "./teaching-outline";
import { readinessRingTone } from "./readiness-ring";
import "./readiness.css";

const settingsFormSchema = z.object({
  ...readinessSettingsInputSchema.shape,
  meeting_url: z
    .string()
    .trim()
    .max(2000)
    .refine((value) => !value || Boolean(meetingHref(value))),
  preparation_deadline: z.string(),
});
const taskFormSchema = readinessTaskInputSchema.extend({
  due_at: z.string(),
});

/** Render an instant in its intended zone for editing; conversion back to an instant is validated when saving. */
function localTime(value: string | null, zone: string) {
  return value
    ? DateTime.fromISO(value).setZone(zone).toFormat("yyyy-MM-dd'T'HH:mm")
    : "";
}

/** Distinguish a stale reviewed version from an ordinary failed write without displaying raw server details. */
function WriteError({ error }: { error: unknown }) {
  const { t } = useTranslation("readiness");
  const stale = Boolean(
    error &&
    typeof error === "object" &&
    "code" in error &&
    (error.code === "PT409" || error.code === "40001"),
  );
  return <Notice kind="error">{t(stale ? "stale" : "error")}</Notice>;
}

/** Use a readable status label as well as colour so preparation state is accessible. */
function Status({ value }: { value: CourseReadiness["status"] }) {
  const { t } = useTranslation("readiness");
  return (
    <span className={`readiness-status readiness-status-${value}`}>
      {value === "ready" || value === "completed" ? (
        <Check size={16} aria-hidden="true" />
      ) : (
        <CircleAlert size={16} aria-hidden="true" />
      )}
      {t(value)}
    </span>
  );
}

/** Display the same server-calculated progress in the overview and detail. */
function CourseProgressRing({
  course,
}: {
  course: Pick<
    CourseReadiness,
    "percentage" | "completed_count" | "applicable_count"
  >;
}) {
  const { t } = useTranslation("readiness");
  return (
    <ProgressRing
      className={`readiness-ring ${readinessRingTone(course.percentage)}`}
      label={t("checklist")}
      value={course.percentage}
      valueText={`${t("percent", { value: course.percentage })}. ${t(
        "progress",
        {
          complete: course.completed_count,
          total: course.applicable_count,
        },
      )}`}
    />
  );
}

/** Isolate each receipt/task action and refresh its projection only after an acknowledged server response. */
function Action({
  children,
  write,
  label,
  disabled = false,
  checked,
}: {
  children: string;
  write: (request: string) => Promise<unknown>;
  label?: string;
  disabled?: boolean;
  checked?: boolean;
}) {
  const { t } = useTranslation("readiness");
  const online = useOnline();
  const client = useQueryClient();
  const [request] = useState(() => crypto.randomUUID());
  const mutation = useMutation({
    mutationFn: () => write(request),
    onSuccess: () => refreshReadiness(client),
  });
  return (
    <div className="readiness-action">
      {checked === undefined ? (
        <Button
          type="button"
          variant="secondary"
          aria-label={label}
          disabled={disabled || !online || mutation.isPending}
          onClick={() => mutation.mutate()}
        >
          {children}
        </Button>
      ) : (
        <label className="checkbox-label">
          <input
            type="checkbox"
            aria-label={label}
            checked={checked}
            disabled={disabled || !online || mutation.isPending}
            onChange={() => mutation.mutate()}
          />
          {children}
        </label>
      )}
      {mutation.isPending && (
        <p className="muted readiness-action-status" role="status">
          {t("saving")}
        </p>
      )}
      {mutation.isError && <WriteError error={mutation.error} />}
      {mutation.isSuccess && (
        <p className="muted readiness-action-status" role="status">
          <Check size={14} aria-hidden="true" />
          {t("saved")}
        </p>
      )}
    </div>
  );
}

/** Keep the opening settings version bound to this form; background updates cannot silently approve a newer configuration. */
function SettingsForm({
  course,
  onDone,
}: {
  course: CourseReadiness;
  onDone: () => void;
}) {
  const { t } = useTranslation("readiness");
  const client = useQueryClient();
  const online = useOnline();
  const request = useRequestKey();
  const [timeError, setTimeError] = useState(false);
  const {
    register,
    handleSubmit,
    formState: { errors },
  } = useForm<z.infer<typeof settingsFormSchema>>({
    resolver: zodResolver(settingsFormSchema),
    defaultValues: {
      ...course.settings,
      preparation_deadline: localTime(
        course.settings.preparation_deadline,
        course.time_zone,
      ),
    },
  });
  const save = useMutation({
    mutationFn: async (values: z.infer<typeof settingsFormSchema>) => {
      setTimeError(false);
      const deadline = zonedInstantForEdit(
        values.preparation_deadline,
        course.time_zone,
        localTime(course.settings.preparation_deadline, course.time_zone),
        course.settings.preparation_deadline,
      );
      if (values.preparation_deadline && !deadline) {
        setTimeError(true);
        throw new Error("invalid_time");
      }
      const payload = { ...values, preparation_deadline: deadline };
      return saveReadinessSettings(
        course.id,
        payload,
        course.settings.version,
        request.forInput(JSON.stringify(payload)),
      );
    },
    onSuccess: async () => {
      await refreshReadiness(client);
      onDone();
    },
  });
  return (
    <form noValidate onSubmit={handleSubmit((values) => save.mutate(values))}>
      <div className="readiness-settings-grid">
        <Field
          id="readiness-meeting"
          label={t("meeting")}
          error={Boolean(errors.meeting_url)}
        >
          <input
            id="readiness-meeting"
            type="url"
            {...register("meeting_url")}
          />
        </Field>
        <Field
          id="readiness-deadline"
          label={t("deadline")}
          hint={t("deadlineHint", { zone: course.time_zone })}
          error={Boolean(errors.preparation_deadline) || timeError}
        >
          <input
            id="readiness-deadline"
            type="datetime-local"
            {...register("preparation_deadline")}
          />
        </Field>
      </div>
      <fieldset className="readiness-requirement-flags">
        <legend>{t("requirementsHeading")}</legend>
        {(
          [
            "materials_required",
            "customer_required",
            "contact_required",
            "agreement_required",
            "instructions_required",
          ] as const
        ).map((flag) => (
          <label className="checkbox-label" key={flag}>
            <input type="checkbox" {...register(flag)} />
            {t(flag)}
          </label>
        ))}
      </fieldset>
      <Field
        id="readiness-instructions"
        label={t("instructions")}
        error={Boolean(errors.instructions)}
      >
        <textarea
          id="readiness-instructions"
          rows={7}
          {...register("instructions")}
        />
      </Field>
      <div className="readiness-controls">
        <Button disabled={!online || save.isPending}>{t("save")}</Button>
        <Button type="button" variant="ghost" onClick={onDone}>
          {t("cancel")}
        </Button>
      </div>
      {save.isError && <WriteError error={save.error} />}
    </form>
  );
}

/** Choose a responsible identity from the scoped course data; PostgreSQL rechecks assignment and management authority. */
function TaskForm({
  course,
  task,
  onDone,
}: {
  course: CourseReadiness;
  task: ReadinessTask | null;
  onDone: () => void;
}) {
  const { t } = useTranslation("readiness");
  const client = useQueryClient();
  const online = useOnline();
  const request = useRequestKey();
  const [timeError, setTimeError] = useState(false);
  const people = Array.from(
    new Map(
      [
        ...course.responsible_people,
        ...(task
          ? [
              {
                id: task.responsible_user_id,
                display_name: task.responsible_name,
              },
            ]
          : []),
      ].map((person) => [person.id, person]),
    ).values(),
  );
  const {
    register,
    handleSubmit,
    formState: { errors },
  } = useForm<z.infer<typeof taskFormSchema>>({
    resolver: zodResolver(taskFormSchema),
    defaultValues: {
      title: task?.title ?? "",
      responsible_user_id: task?.responsible_user_id ?? people[0]?.id ?? "",
      required: task?.required ?? true,
      due_at: localTime(task?.due_at ?? null, course.time_zone),
      archived: false,
    },
  });
  const save = useMutation({
    mutationFn: async (values: z.infer<typeof taskFormSchema>) => {
      setTimeError(false);
      const originalDue = task?.due_at ?? null;
      const due = zonedInstantForEdit(
        values.due_at,
        course.time_zone,
        localTime(originalDue, course.time_zone),
        originalDue,
      );
      if (values.due_at && !due) {
        setTimeError(true);
        throw new Error("invalid_time");
      }
      const payload = { ...values, due_at: due };
      return saveReadinessTask(
        course.id,
        task?.id ?? null,
        payload,
        task?.version ?? 0,
        request.forInput(JSON.stringify(payload)),
      );
    },
    onSuccess: async () => {
      await refreshReadiness(client);
      onDone();
    },
  });
  return (
    <form noValidate onSubmit={handleSubmit((values) => save.mutate(values))}>
      <Field
        id="readiness-task-title"
        label={t("taskTitle")}
        error={Boolean(errors.title)}
      >
        <input id="readiness-task-title" {...register("title")} />
      </Field>
      <Field
        id="readiness-task-owner"
        label={t("taskOwner")}
        error={Boolean(errors.responsible_user_id)}
      >
        <select id="readiness-task-owner" {...register("responsible_user_id")}>
          {people.map((person) => (
            <option value={person.id} key={person.id}>
              {person.display_name}
            </option>
          ))}
        </select>
      </Field>
      <Field
        id="readiness-task-due"
        label={t("taskDue")}
        hint={t("deadlineHint", { zone: course.time_zone })}
        error={Boolean(errors.due_at) || timeError}
      >
        <input
          id="readiness-task-due"
          type="datetime-local"
          {...register("due_at")}
        />
      </Field>
      <label className="checkbox-label">
        <input type="checkbox" {...register("required")} />
        {t("required")}
      </label>
      {task && (
        <label className="checkbox-label">
          <input type="checkbox" {...register("archived")} />
          {t("archiveTask")}
        </label>
      )}
      <div className="readiness-controls">
        <Button disabled={!online || save.isPending}>{t("save")}</Button>
        <Button type="button" variant="ghost" onClick={onDone}>
          {t("cancel")}
        </Button>
      </div>
      {save.isError && <WriteError error={save.error} />}
    </form>
  );
}

const checklistFilters = [
  "allChecks",
  "openChecks",
  "completedChecks",
] as const;

type ChecklistFilter = (typeof checklistFilters)[number];
type RingFilter = Exclude<ChecklistFilter, "allChecks">;

/** Convert a directional drag into a checklist filter while preserving native button activation. */
function ReadinessRingControl({
  course,
  checklistId,
  nextFilter,
  onSelect,
}: {
  course: CourseReadiness;
  checklistId: string;
  nextFilter: RingFilter;
  onSelect: (filter: RingFilter) => void;
}) {
  const { t } = useTranslation("readiness");
  const ring = useRef<HTMLDivElement>(null);
  const gesture = useRef<{
    pointer: number;
    centerX: number;
    centerY: number;
    previousAngle: number;
    rotation: number;
  } | null>(null);
  const ignorePointerClick = useRef(false);
  const hintId = useId();

  function start(event: PointerEvent<HTMLButtonElement>) {
    if (!event.isPrimary || event.button !== 0) return;
    ignorePointerClick.current = false;
    const bounds = ring.current?.getBoundingClientRect();
    if (!bounds) return;
    const centerX = bounds.left + bounds.width / 2;
    const centerY = bounds.top + bounds.height / 2;
    const x = event.clientX - centerX;
    const y = event.clientY - centerY;
    const radius = Math.hypot(x, y);
    // Only start a rotation near the arc. The center and text are simple tap targets.
    if (radius < bounds.width / 4 || radius > bounds.width / 2) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    gesture.current = {
      pointer: event.pointerId,
      centerX,
      centerY,
      previousAngle: Math.atan2(y, x),
      rotation: 0,
    };
  }

  function track(event: PointerEvent<HTMLButtonElement>) {
    const active = gesture.current;
    if (!active || active.pointer !== event.pointerId) return;
    const x = event.clientX - active.centerX;
    const y = event.clientY - active.centerY;
    if (Math.hypot(x, y) < 12) {
      ignorePointerClick.current = true;
      gesture.current = null;
      return;
    }
    const angle = Math.atan2(y, x);
    const delta = angle - active.previousAngle;
    // Use the shortest signed step when the pointer crosses the angle seam.
    active.rotation += Math.atan2(Math.sin(delta), Math.cos(delta));
    active.previousAngle = angle;
  }

  function finish(event: PointerEvent<HTMLButtonElement>) {
    track(event);
    const active = gesture.current;
    if (!active || active.pointer !== event.pointerId) return;
    gesture.current = null;
    if (Math.abs(active.rotation) < Math.PI / 5) return;
    ignorePointerClick.current = true;
    onSelect(active.rotation > 0 ? "completedChecks" : "openChecks");
  }

  function cancel(event: PointerEvent<HTMLButtonElement>) {
    if (gesture.current?.pointer === event.pointerId) gesture.current = null;
  }

  return (
    <div className="readiness-ring-control">
      <div ref={ring}>
        <CourseProgressRing course={course} />
      </div>
      <button
        type="button"
        className="readiness-ring-trigger"
        aria-controls={checklistId}
        aria-describedby={hintId}
        onPointerDown={start}
        onPointerMove={track}
        onPointerUp={finish}
        onPointerCancel={cancel}
        onLostPointerCapture={cancel}
        onClick={(event) => {
          if (event.detail === 0 || !ignorePointerClick.current)
            onSelect(nextFilter);
          ignorePointerClick.current = false;
        }}
      >
        {t(
          nextFilter === "openChecks"
            ? "showOpenChecks"
            : "showCompletedChecks",
        )}
      </button>
      <small className="muted" id={hintId}>
        {t("ringDragHint")}
      </small>
    </div>
  );
}

/** Keep material confirmations beside the corresponding teaching dates in the checklist. */
function MaterialPreparation({
  course,
  actor,
  materialAccess,
}: {
  course: CourseReadiness;
  actor: string;
  materialAccess: boolean;
}) {
  const { t, i18n } = useTranslation("readiness");
  if (!course.prepared_days?.length) return null;
  return (
    <div className="readiness-check-action readiness-materials">
      {materialAccess && (
        <TextLink to={`/courses/${course.id}/workspace#course-materials`}>
          {t("openMaterials")}
        </TextLink>
      )}
      <ul className="readiness-preparation" aria-label={t("preparedDays")}>
        {course.prepared_days.map((day) => {
          const date = DateTime.fromISO(day.day, { zone: course.time_zone })
            .setLocale(i18n.language)
            .toLocaleString(DateTime.DATE_FULL);
          return (
            <li key={day.lecturer_id + day.day + day.schedule_key}>
              <div className="readiness-preparation-date">
                <ProgressRing
                  className="readiness-day-ring"
                  label={t("materialProgress", { date })}
                  value={day.prepared ? 100 : 0}
                  valueText={t(day.prepared ? "prepared" : "missing")}
                />
                <div>
                  <time dateTime={day.day}>{date}</time>
                  {course.can_manage && (
                    <small className="muted">{day.display_name}</small>
                  )}
                </div>
              </div>
              {day.lecturer_id === actor ? (
                <Action
                  label={t("confirmPreparedDate", { date })}
                  checked={day.prepared}
                  disabled={day.prepared}
                  write={() =>
                    markCourseDayPrepared(course.id, day.day, day.schedule_key)
                  }
                >
                  {t("confirmPrepared")}
                </Action>
              ) : (
                <span className="readiness-check-state">
                  {t(day.prepared ? "prepared" : "missing")}
                </span>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** A lecturer confirms the current access details for their exact allocation. */
function AccessPreparation({
  course,
  actor,
}: {
  course: CourseReadiness;
  actor: string;
}) {
  const { t } = useTranslation("readiness");
  if (!course.access_checks?.length) return null;
  return (
    <ul className="readiness-preparation">
      {course.access_checks.map(
        ({ id, display_name, access_key, prepared }) => (
          <li key={id}>
            {course.can_manage && <span>{display_name}</span>}
            {id === actor && access_key ? (
              <Action
                checked={prepared}
                key={access_key}
                write={() =>
                  setCourseAccessPrepared(course.id, access_key, !prepared)
                }
              >
                {t("confirmAccess")}
              </Action>
            ) : (
              <span>
                {t(
                  prepared
                    ? "prepared"
                    : access_key
                      ? "missing"
                      : "deliveryBeforeAccess",
                )}
              </span>
            )}
          </li>
        ),
      )}
    </ul>
  );
}

const examStateText = {
  undecided: "examUndecided",
  required: "examRequired",
  prepared: "examPrepared",
  none: "examNone",
} as const;

/** Check whether the course room has an exam section before linking to it. */
function ExamDecision({
  run,
  actor,
  decision,
  allowLms,
}: {
  run: string;
  actor: string;
  decision: NonNullable<CourseReadiness["exam_decision"]>;
  allowLms: boolean;
}) {
  const { t } = useTranslation("readiness");
  const online = useOnline();
  const needsDecision =
    decision.state === "undecided" || decision.state === "required";
  const navigation = useQuery({
    ...courseWorkspaceNavigationQuery(actor, run),
    enabled: online && needsDecision && allowLms,
  });
  return (
    <div className="readiness-check-action">
      <p>{t(examStateText[decision.state])}</p>
      {needsDecision && (
        <div className="readiness-controls">
          {allowLms &&
            online &&
            (navigation.isError ? (
              <ErrorState retry={() => void navigation.refetch()} />
            ) : !navigation.isFetchedAfterMount ? (
              <Loading />
            ) : navigation.data?.lms_enabled ? (
              <TextLink to={`/courses/${run}/workspace#course-exam`}>
                {t("openExam")}
              </TextLink>
            ) : (
              <span className="muted">{t("examSetupPremium")}</span>
            ))}
          {decision.state === "undecided" && decision.can_confirm_none && (
            <Action
              key={decision.version}
              write={() => confirmCourseWithoutExam(run, decision.version)}
            >
              {t("confirmNoExam")}
            </Action>
          )}
        </div>
      )}
    </div>
  );
}

/** Join visible requirements, exact material gateways, task actions and versioned instructions without exposing contract records. */
function CourseDetail({
  course,
  actor,
  embedded = false,
}: {
  course: CourseReadiness;
  actor: string;
  embedded?: boolean;
}) {
  const { t, i18n } = useTranslation(["readiness", "courseJsonTransfer"]);
  const online = useOnline();
  const lmsAvailability = useInternalLmsAvailability();
  const allowLms = !portalInternalEdition || lmsAvailability === true;
  const ownMaterials = course.prepared_days?.some(
    (day) => day.lecturer_id === actor,
  );
  const entitlement = useQuery({
    ...courseWorkspaceEntitlementQuery(actor, course.id),
    enabled: online && allowLms && Boolean(ownMaterials),
  });
  const materialAccess =
    online &&
    allowLms &&
    entitlement.isSuccess &&
    entitlement.data.lms_enabled === true;
  const canEditPlanning =
    online &&
    portalInternalEdition &&
    course.can_manage &&
    !course.company_preparation;
  const roles = useQuery({
    ...userRolesQuery(actor),
    enabled: canEditPlanning,
  });
  const workspace = `/courses/${course.id}/workspace`;
  const courseDetail = `/courses?run=${course.id}`;
  const [checklistFilter, setChecklistFilter] =
    useState<ChecklistFilter>("allChecks");
  const checklistId = useId();
  const checklistHeading = useRef<HTMLHeadingElement>(null);
  const { hash, key } = useLocation();
  useEffect(() => {
    if (embedded && hash === "#course-preparation") {
      checklistHeading.current?.focus();
    }
  }, [embedded, hash, key]);
  const nextFilter =
    checklistFilter === "openChecks" ? "completedChecks" : "openChecks";
  const visibleChecks = course.checks.filter((check) => {
    if (
      !check.applicable ||
      !isCourseStartCheck(check.code) ||
      (check.code === "exam" && !course.exam_decision)
    )
      return false;
    if (checklistFilter === "allChecks") return true;
    return (
      check.applicable &&
      check.complete === (checklistFilter === "completedChecks")
    );
  });
  const [settingsEdit, setSettingsEdit] = useState<CourseReadiness>();
  const [taskEdit, setTaskEdit] = useState<{
    course: CourseReadiness;
    task: ReadinessTask | null;
  }>();
  const progress = t("progress", {
    complete: course.completed_count,
    total: course.applicable_count,
  });
  const href = course.company_platform ? null : meetingHref(course.meeting_url);
  const deadline =
    course.effective_deadline ?? course.settings.preparation_deadline;
  const overdue = Boolean(
    deadline && Date.parse(deadline) <= Date.parse(course.as_of),
  );
  return (
    <>
      {!embedded && (
        <div className="readiness-detail-header panel">
          <ReadinessRingControl
            course={course}
            checklistId={checklistId}
            nextFilter={nextFilter}
            onSelect={(filter) => {
              setChecklistFilter(filter);
              checklistHeading.current?.focus();
            }}
          />
          <div className="readiness-detail-summary">
            <h2>{t("checklist")}</h2>
            <p>{progress}</p>
            <Status value={course.status} />
            <p className="muted">{t("missingHelp")}</p>
            {deadline && (
              <p>
                <strong>{t("deadline")}: </strong>
                {dateTime(deadline, i18n.language, course.time_zone)}
              </p>
            )}
            <p className="muted">
              {t("asOf", {
                date: dateTime(course.as_of, i18n.language, course.time_zone),
              })}
            </p>
          </div>
        </div>
      )}
      {!embedded && <CourseStartPanel actor={actor} run={course.id} />}
      <div className={embedded ? undefined : "readiness-detail-grid"}>
        <section
          className="panel readiness-checklist"
          id={embedded ? "course-preparation" : undefined}
          aria-label={t("checklist")}
        >
          <div className="section-heading">
            <h2 ref={checklistHeading} tabIndex={-1}>
              {t("requirementsTitle")}
            </h2>
            <ClipboardCheck aria-hidden="true" />
          </div>
          {embedded && (
            <div className="readiness-progress">
              <CourseProgressRing course={course} />
              <span>{progress}</span>
              <Status value={course.status} />
              <TextLink to={`/readiness/${course.id}`}>
                {t("openFullReadiness")}
              </TextLink>
            </div>
          )}
          {embedded && deadline && (
            <p className="muted">
              {t("deadline")}:{" "}
              {dateTime(deadline, i18n.language, course.time_zone)}
            </p>
          )}
          <div className="readiness-checklist-toolbar">
            <div
              className="readiness-checklist-filters"
              role="group"
              aria-label={t("filterChecks")}
            >
              {checklistFilters.map((filter) => (
                <Button
                  key={filter}
                  type="button"
                  variant={checklistFilter === filter ? "default" : "secondary"}
                  aria-pressed={checklistFilter === filter}
                  aria-controls={checklistId}
                  onClick={() => setChecklistFilter(filter)}
                >
                  {t(filter)}
                </Button>
              ))}
            </div>
            {canEditPlanning &&
              roles.isSuccess &&
              hasCourseJsonTransferRole(roles.data) && (
                <MoreActions key={key}>
                  <Button asChild variant="secondary">
                    <Link
                      to={`/admin/platform/json?kind=course_readiness&id=${encodeURIComponent(course.id)}`}
                    >
                      {t("courseJsonTransfer:readinessSettingsJson")}
                    </Link>
                  </Button>
                </MoreActions>
              )}
          </div>
          {visibleChecks.length ? (
            <ul id={checklistId}>
              {visibleChecks.map((check) => (
                <li
                  key={check.code}
                  className={!check.complete ? "readiness-check-missing" : ""}
                >
                  <div className="readiness-check-label">
                    <span
                      className={`readiness-check-icon ${check.complete ? "readiness-check-ok" : ""}`}
                      aria-hidden="true"
                    >
                      {check.complete ? (
                        <Check size={18} />
                      ) : (
                        <CircleAlert size={18} />
                      )}
                    </span>
                    <div>
                      <strong>{t(`requirements.${check.code}`)}</strong>
                      <small>
                        {t("responsible", { name: t(check.responsible) })}
                      </small>
                    </div>
                  </div>
                  <div className="readiness-check-result">
                    <span className="readiness-check-state">
                      {t(
                        check.complete
                          ? "complete"
                          : overdue
                            ? "overdue"
                            : "missing",
                      )}
                    </span>
                    {!check.complete &&
                      check.code !== "exam" &&
                      (check.code === "delivery" && course.can_manage ? (
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          disabled={!online}
                          onClick={() => setSettingsEdit(course)}
                        >
                          {t("openDelivery")}
                        </Button>
                      ) : check.code === "contact" && course.jobs.length > 0 ? (
                        <TextLink
                          to={`/jobs/${encodeURIComponent(course.jobs[0].id)}#job-briefing`}
                        >
                          {t("openContact")}
                        </TextLink>
                      ) : (
                        check.href && (
                          <TextLink
                            to={
                              !allowLms &&
                              check.href.split(/[?#]/, 1)[0] === workspace
                                ? courseDetail
                                : course.company_preparation &&
                                    check.code === "delivery" &&
                                    check.href ===
                                      `${workspace}#course-overview`
                                  ? `${workspace}#course-schedule`
                                  : course.company_preparation &&
                                      check.code === "contact" &&
                                      check.href.split(/[?#]/, 1)[0] ===
                                        "/client"
                                    ? "/courses"
                                    : check.href
                            }
                          >
                            {t(
                              check.code === "delivery"
                                ? "openDelivery"
                                : check.code === "contact"
                                  ? "openContact"
                                  : "openStaffing",
                            )}
                          </TextLink>
                        )
                      ))}
                  </div>
                  {check.code === "instructions" && (
                    <MaterialPreparation
                      course={course}
                      actor={actor}
                      materialAccess={materialAccess}
                    />
                  )}
                  {check.code === "sessions" &&
                    !check.complete &&
                    course.can_manage &&
                    (course.staffed && course.starts_at ? (
                      <div className="readiness-check-action">
                        <Action
                          key={course.settings.version}
                          write={(request) =>
                            confirmCourseSessions(
                              course.id,
                              course.settings.version,
                              request,
                            )
                          }
                        >
                          {t("confirmSessions")}
                        </Action>
                      </div>
                    ) : (
                      <p className="muted readiness-check-action">
                        {t("staffingFirst")}
                      </p>
                    ))}
                  {check.code === "exam" && course.exam_decision && (
                    <ExamDecision
                      run={course.id}
                      actor={actor}
                      decision={course.exam_decision}
                      allowLms={allowLms}
                    />
                  )}
                  {check.code === "access" && (
                    <AccessPreparation course={course} actor={actor} />
                  )}
                  {check.code === "teaching_outline" && (
                    <TeachingOutlinePreparation course={course} actor={actor} />
                  )}
                </li>
              ))}
            </ul>
          ) : (
            <p id={checklistId} role="status" className="muted">
              {t(`${checklistFilter}Empty`)}
            </p>
          )}
        </section>
        {!embedded && (
          <aside className="readiness-context">
            <section className="panel">
              <h2>{t(course.delivery_type)}</h2>
              {course.starts_at ? (
                <p>
                  {dateTime(course.starts_at, i18n.language, course.time_zone)}
                  {course.ends_at && (
                    <>
                      {" "}
                      —{" "}
                      {dateTime(
                        course.ends_at,
                        i18n.language,
                        course.time_zone,
                      )}
                    </>
                  )}
                </p>
              ) : (
                <p className="muted">{t("noDate")}</p>
              )}
              <p className="muted">{course.time_zone}</p>
              {course.venue && (
                <p>
                  <strong>{t("venue")}: </strong>
                  {course.venue}
                </p>
              )}
              {course.company_platform && <p>{t("companyPlatform")}</p>}
              {href && (
                <a
                  className="text-link"
                  href={href}
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  {t("meetingOpen")}
                  <ArrowRight size={16} aria-hidden="true" />
                </a>
              )}
              <div className="readiness-controls">
                <TextLink to={courseDetail}>{t("openCourse")}</TextLink>
                {course.can_manage && (
                  <Button
                    variant="secondary"
                    disabled={!online}
                    onClick={() => setSettingsEdit(course)}
                  >
                    {t("editSettings")}
                  </Button>
                )}
              </div>
            </section>
            <section className="panel">
              <h2>{t("documents")}</h2>
              {course.documents.length ? (
                <ul className="readiness-documents">
                  {course.documents.map((document) => (
                    <li key={document.id}>
                      <DocumentAttachment documentId={document.id} />
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="muted">{t("noDocuments")}</p>
              )}
              <TextLink to="/files">{t("openFiles")}</TextLink>
            </section>
            {course.jobs.length > 0 && (
              <section className="panel">
                <h2>{t("jobs")}</h2>
                <ul className="readiness-documents">
                  {course.jobs.map((job) => (
                    <li key={job.id}>
                      <Link to={`/jobs/${job.id}`}>{job.title}</Link>
                    </li>
                  ))}
                </ul>
              </section>
            )}
          </aside>
        )}
      </div>
      {course.settings.instructions.trim() && (
        <section
          className="panel readiness-instructions"
          aria-label={t("instructions")}
        >
          <h2>
            {t("instructionsVersion", {
              version: course.settings.instruction_version,
            })}
          </h2>
          <p className="readiness-authored">{course.settings.instructions}</p>
          {course.can_acknowledge &&
            (course.lecturers.find((lecturer) => lecturer.id === actor)
              ?.acknowledged ? (
              <p className="muted" role="status">
                {t("acknowledged")}
              </p>
            ) : (
              <Action
                key={`instructions-${course.settings.instruction_version}`}
                write={(request) =>
                  acknowledgeCourseInstructions(
                    course.id,
                    course.settings.instruction_version,
                    request,
                  )
                }
              >
                {t("acknowledge")}
              </Action>
            ))}
        </section>
      )}
      {embedded && (
        <section className="panel readiness-tasks" aria-label={t("tasks")}>
          <div className="section-heading">
            <h2>{t("tasks")}</h2>
            <TextLink to={`/readiness/${course.id}`}>
              {t("openFullReadiness")}
            </TextLink>
          </div>
          {course.tasks.length ? (
            <>
              <p className="muted">
                {t("tasksSummary", {
                  done: course.tasks.filter((task) => task.completed_at).length,
                  total: course.tasks.length,
                })}
              </p>
              <ul>
                {course.tasks
                  .filter((task) => !task.completed_at)
                  .slice(0, 3)
                  .map((task) => (
                    <li key={task.id}>
                      <div>
                        <h3>{task.title}</h3>
                        <p className="muted">
                          {t("responsible", { name: task.responsible_name })} ·{" "}
                          {t(task.required ? "required" : "optional")}
                        </p>
                      </div>
                    </li>
                  ))}
              </ul>
            </>
          ) : (
            <p className="muted">{t("noTasks")}</p>
          )}
        </section>
      )}
      {!embedded && (
        <section className="panel readiness-tasks" aria-label={t("tasks")}>
          <div className="section-heading">
            <h2>{t("tasks")}</h2>
            {course.can_manage && (
              <Button
                variant="secondary"
                disabled={!online}
                onClick={() => setTaskEdit({ course, task: null })}
              >
                {t("newTask")}
              </Button>
            )}
          </div>
          {course.tasks.length ? (
            <ul>
              {course.tasks.map((task) => (
                <li key={task.id}>
                  <div>
                    <h3>{task.title}</h3>
                    <p className="muted">
                      {t("responsible", { name: task.responsible_name })} ·{" "}
                      {t(task.required ? "required" : "optional")}
                    </p>
                    <p>
                      {task.due_at
                        ? `${t("taskDue")}: ${dateTime(task.due_at, i18n.language, course.time_zone)}`
                        : t("noDeadline")}
                    </p>
                    {task.completed_at && (
                      <p>
                        {t("doneAt", {
                          date: dateTime(
                            task.completed_at,
                            i18n.language,
                            course.time_zone,
                          ),
                        })}
                      </p>
                    )}
                  </div>
                  <div className="readiness-controls">
                    {task.can_complete && (
                      <Action
                        key={`${task.id}-${task.version}`}
                        write={(request) =>
                          completeReadinessTask(
                            task.id,
                            !task.completed_at,
                            task.version,
                            request,
                          )
                        }
                      >
                        {t(task.completed_at ? "reopenTask" : "markComplete")}
                      </Action>
                    )}
                    {course.can_manage && (
                      <Button
                        variant="ghost"
                        disabled={!online}
                        onClick={() => setTaskEdit({ course, task })}
                      >
                        {t("editTask")}
                      </Button>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          ) : (
            <p className="muted">{t("noTasks")}</p>
          )}
        </section>
      )}
      {!embedded && (
        <p className="muted readiness-completion-hint">{t("completionHint")}</p>
      )}
      <Dialog
        open={Boolean(settingsEdit)}
        onOpenChange={(value) => {
          if (!value) setSettingsEdit(undefined);
        }}
        title={t("settings")}
        description={t("policyHint")}
        wide
      >
        {settingsEdit && (
          <SettingsForm
            course={settingsEdit}
            onDone={() => setSettingsEdit(undefined)}
          />
        )}
      </Dialog>
      <Dialog
        open={Boolean(taskEdit)}
        onOpenChange={(value) => {
          if (!value) setTaskEdit(undefined);
        }}
        title={t(taskEdit?.task ? "editTask" : "newTask")}
        description={t("sessionsHint")}
      >
        {taskEdit && (
          <TaskForm
            course={taskEdit.course}
            task={taskEdit.task}
            onDone={() => setTaskEdit(undefined)}
          />
        )}
      </Dialog>
    </>
  );
}

/** Filter and present already-authorised course snapshots without manufacturing a writable readiness score. */
function Overview({
  courses,
  privateSearch,
  actor,
  returnFocus,
  pending,
}: {
  courses: ReadinessOverviewItem[];
  privateSearch: string;
  actor: string;
  returnFocus: string | null;
  pending: boolean;
}) {
  const { t, i18n } = useTranslation("readiness");
  const { pathname } = useLocation();
  const searchField = useRef<HTMLInputElement>(null);
  const resultSummary = useRef<HTMLParagraphElement>(null);
  const accents = useMemo(() => courseCardAccents(courses), [courses]);
  const [filters, setFilters] = useSearchParams();
  useEffect(() => {
    if (!returnFocus || pending) return;
    const frame = window.requestAnimationFrame(() => {
      if (document.activeElement === document.body)
        (
          document.getElementById(returnFocus) ?? resultSummary.current
        )?.focus();
    });
    return () => window.cancelAnimationFrame(frame);
  }, [pending, returnFocus]);
  const statuses = [
    "ready",
    "attention_required",
    "blocked",
    "completed",
  ] as const;
  const search = privateSearch;
  const status =
    statuses.find((value) => value === filters.get("status")) ?? "";
  const past = filters.get("past") === "1";
  const own = filters.get("own") === "1";
  const canFilterOwn = own || courses.some(({ is_mine }) => is_mine);
  const activeCount = [search.trim(), status, past, own].filter(Boolean).length;
  function setFilter(key: "q" | "status" | "past" | "own", value: string) {
    setFilters(
      (previous) => {
        const next = new URLSearchParams(previous);
        // A search can contain a customer name. Keep it out of request URLs.
        next.delete("q");
        if (key !== "q") {
          if (value) next.set(key, value);
          else next.delete(key);
        }
        return next;
      },
      {
        replace: true,
        state: {
          readinessSearch: { actor, value: key === "q" ? value : search },
        },
      },
    );
  }
  const filterQuery = new URLSearchParams();
  if (status) filterQuery.set("status", status);
  if (past) filterQuery.set("past", "1");
  if (own) filterQuery.set("own", "1");
  const detailSearch = filterQuery.toString();
  const [openedAt] = useState(() => Date.now());
  const now = Math.max(
    openedAt,
    ...courses.map((course) => Date.parse(course.as_of)),
  );
  const filtered = courses.filter(
    (course) =>
      (past || !course.ends_at || Date.parse(course.ends_at) >= now) &&
      (!status || status === course.status) &&
      (!own || course.is_mine) &&
      [course.title, course.organisation_name]
        .join(" ")
        .toLowerCase()
        .includes(search.trim().toLowerCase()),
  );
  return (
    <>
      <div className="result-tools">
        <p
          className="result-filter-context readiness-result-summary"
          ref={resultSummary}
          tabIndex={-1}
        >
          {!pending && t("matchingCourses", { count: filtered.length })}
        </p>
        <ResultFilter label={t("listFilters")} activeCount={activeCount}>
          <div className="readiness-filters">
            <Field id="readiness-search" label={t("search")}>
              <input
                type="search"
                id="readiness-search"
                ref={searchField}
                value={search}
                onChange={(event) => setFilter("q", event.target.value)}
              />
            </Field>
            <Field id="readiness-filter" label={t("filter")}>
              <select
                id="readiness-filter"
                value={status}
                onChange={(event) => setFilter("status", event.target.value)}
              >
                <option value="">{t("all")}</option>
                {statuses.map((value) => (
                  <option key={value} value={value}>
                    {t(value)}
                  </option>
                ))}
              </select>
            </Field>
            <label className="checkbox-label">
              <input
                type="checkbox"
                checked={past}
                onChange={(event) =>
                  setFilter("past", event.target.checked ? "1" : "")
                }
              />
              {t("includePast")}
            </label>
            {canFilterOwn && (
              <label className="checkbox-label">
                <input
                  type="checkbox"
                  checked={own}
                  onChange={(event) =>
                    setFilter("own", event.target.checked ? "1" : "")
                  }
                />
                {t("myAssignmentsOnly")}
              </label>
            )}
            {activeCount > 0 && (
              <Button
                variant="ghost"
                className="readiness-clear-filters"
                onClick={() => {
                  setFilters(
                    (previous) => {
                      const next = new URLSearchParams(previous);
                      for (const key of ["status", "past", "own", "q"])
                        next.delete(key);
                      return next;
                    },
                    { replace: true, state: null },
                  );
                  searchField.current?.focus();
                }}
              >
                {t("clearFilters")}
              </Button>
            )}
          </div>
        </ResultFilter>
      </div>
      {pending ? (
        <Loading />
      ) : !courses.length ? (
        <section className="panel">
          <p>{t("empty")}</p>
        </section>
      ) : !filtered.length ? (
        <section className="panel">
          <p>{t("noMatches")}</p>
        </section>
      ) : (
        <div className="readiness-cards">
          {filtered.map((course) => {
            const detailRoute = {
              pathname: `/readiness/${course.id}`,
              search: detailSearch,
            };
            const detailState = (entry: "title" | "progress") => ({
              readinessSearch: search ? { actor, value: search } : undefined,
              readinessOrigin: {
                actor,
                course: course.id,
                lms: pathname === "/lms",
                entry,
              },
            });
            const progress = t("progress", {
              complete: course.completed_count,
              total: course.applicable_count,
            });
            return (
              <article
                className="panel course-card-surface readiness-card"
                style={accents.get(course.id)}
                key={course.id}
              >
                <div className="section-heading">
                  <ClipboardCheck className="blue" aria-hidden="true" />
                  <Status value={course.status} />
                </div>
                <h2>
                  <Link
                    id={readinessLinkId(course.id, "title")}
                    to={detailRoute}
                    state={detailState("title")}
                  >
                    {course.title}
                  </Link>
                </h2>
                <p className="muted">
                  {course.organisation_name ?? t("noCustomer")}
                </p>
                <p>
                  {course.starts_at
                    ? dateTime(
                        course.starts_at,
                        i18n.language,
                        course.time_zone,
                      )
                    : t("noDate")}
                </p>
                <Link
                  className="readiness-progress"
                  id={readinessLinkId(course.id, "progress")}
                  to={detailRoute}
                  state={detailState("progress")}
                  aria-label={t("openProgress", {
                    percent: course.percentage,
                    progress,
                    title: course.title,
                  })}
                >
                  <CourseProgressRing course={course} />
                  <span>{progress}</span>
                </Link>
                <ul className="readiness-missing-preview">
                  {course.checks
                    .filter(
                      (check) =>
                        check.applicable &&
                        !check.complete &&
                        isCourseStartCheck(check.code),
                    )
                    .slice(0, 3)
                    .map((check) => (
                      <li key={check.code}>
                        {t(`requirements.${check.code}`)} ·{" "}
                        {t(check.responsible)}
                      </li>
                    ))}
                </ul>
                {course.preparation_deadline && (
                  <p className="muted">
                    {t("deadline")}:{" "}
                    {dateTime(
                      course.preparation_deadline,
                      i18n.language,
                      course.time_zone,
                    )}
                  </p>
                )}
              </article>
            );
          })}
        </div>
      )}
    </>
  );
}

/** Target the opener inside the currently permitted overview after back navigation. */
function readinessLinkId(course: string, entry: "title" | "progress") {
  return `readiness-card-${course}-${entry}`;
}

/** Mount the authoritative preparation list in the course detail with the same access boundary as the legacy route. */
export function CoursePreparationPanel({
  run,
  actor,
}: {
  run: string;
  actor: string;
}) {
  const { t } = useTranslation("readiness");
  const courses = useQuery(readinessQuery(actor, run));
  if (isDatabasePermissionDenied(courses.error))
    return <Notice kind="error">{t("unavailableCourse")}</Notice>;
  if (courses.isError)
    return <ErrorState retry={() => void courses.refetch()} />;
  if (courses.isPending) return <Loading />;
  const course = courses.data.find((item) => item.id === run);
  return course ? (
    <CourseDetail
      key={`${actor}:${run}`}
      course={course}
      actor={actor}
      embedded
    />
  ) : (
    <Notice kind="error">{t("unavailableCourse")}</Notice>
  );
}

/** Load either the scoped overview or an exact permitted run; denied reads suppress retained preparation data. */
export function CourseReadinessPage() {
  const { t } = useTranslation("readiness");
  const { session } = useAuth();
  const { id: routeId } = useParams<{ id: string }>();
  const id = routeId?.toLowerCase();
  const { search, state } = useLocation();
  const actor = session!.user.id;
  const savedSearch: unknown = state?.readinessSearch?.value;
  const privateSearch =
    state?.readinessSearch?.actor === actor && typeof savedSearch === "string"
      ? savedSearch
      : "";
  const origin = state?.readinessOrigin;
  const openedFromOverview =
    id &&
    origin?.actor === actor &&
    origin.course === id &&
    (origin.entry === "title" || origin.entry === "progress");
  const lmsAvailability = useInternalLmsAvailability();
  const returnToLms =
    openedFromOverview &&
    origin.lms === true &&
    (!portalInternalEdition || lmsAvailability === true);
  const overviewParams = new URLSearchParams(search);
  overviewParams.delete("q");
  if (returnToLms) overviewParams.set("view", "readiness");
  const returnFocus = state?.readinessReturnFocus;
  const valid = !id || z.string().uuid().safeParse(id).success;
  const online = useOnline();
  const courses = useQuery({
    ...readinessQuery(actor, id),
    enabled: valid && Boolean(id),
  });
  const list = useQuery({
    ...readinessOverviewQuery(actor, overviewParams.get("past") === "1"),
    enabled: !id,
  });
  const active = id ? courses : list;
  const course = id ? courses.data?.find((item) => item.id === id) : undefined;
  const overviewLink = (
    <Link
      className="text-link readiness-back"
      to={{
        pathname: returnToLms ? "/lms" : "/readiness",
        search: overviewParams.toString(),
      }}
      state={{
        readinessSearch: privateSearch
          ? { actor, value: privateSearch }
          : undefined,
        readinessReturnFocus: openedFromOverview
          ? { actor, course: id, entry: origin.entry }
          : undefined,
      }}
    >
      <ArrowLeft size={16} aria-hidden="true" />
      {t("overview")}
    </Link>
  );
  if (
    !valid ||
    (id &&
      (isDatabasePermissionDenied(courses.error) ||
        (courses.isSuccess && !course)))
  )
    return (
      <>
        <PageHeading title={t("title")} />
        <Notice kind="error">{t("unavailableCourse")}</Notice>
        {overviewLink}
      </>
    );
  if (active.isError) return <ErrorState retry={() => void active.refetch()} />;
  if (id && active.isPending) return <Loading />;
  return (
    <>
      <PageHeading
        title={id ? course!.title : t("title")}
        description={t("intro")}
        action={
          <Button
            variant="secondary"
            disabled={!online || active.isFetching}
            onClick={() => void active.refetch()}
          >
            <RefreshCw size={17} aria-hidden="true" />
            {t("refresh")}
          </Button>
        }
      />
      {!online && <Notice kind="error">{t("offline")}</Notice>}
      {id && overviewLink}
      {id ? (
        <CourseDetail
          key={`${actor}:${course!.id}`}
          course={course!}
          actor={actor}
          embedded={course!.company_preparation}
        />
      ) : (
        <Overview
          courses={list.data ?? []}
          pending={list.isPending}
          privateSearch={privateSearch}
          actor={actor}
          returnFocus={
            returnFocus?.actor === actor &&
            z.string().uuid().safeParse(returnFocus.course).success &&
            (returnFocus.entry === "title" || returnFocus.entry === "progress")
              ? readinessLinkId(returnFocus.course, returnFocus.entry)
              : null
          }
        />
      )}
    </>
  );
}
