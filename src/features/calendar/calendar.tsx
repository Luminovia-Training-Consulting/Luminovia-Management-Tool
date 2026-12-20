/**
 * FullCalendar view of own events, confirmed assignments, published global events
 * and course sessions. The visible range bounds each read; each source keeps
 * its own ACL. Private form times become instants before server-confirmed writes.
 */
import { DismissiblePanel } from "../../components/dismissible-panel";
import {
  useBlocker,
  useLocation,
  useNavigate,
  useSearchParams,
} from "react-router-dom";
import { assignmentCalendarMetadataQuery } from "../jobs/discovery-api";
import { CalendarInvitationOverview } from "./invitations";
import {
  calendarColorsQuery,
  defaultCalendarColors,
} from "./calendar-color-api";
import { calendarCourseRunsQuery } from "../operations/data";
import {
  lazy,
  memo,
  Suspense,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type {
  DateSelectArg,
  DatesSetArg,
  DayCellMountArg,
  EventClickArg,
  EventContentArg,
  EventMountArg,
} from "@fullcalendar/core";
import type { DateClickArg } from "@fullcalendar/interaction";
import { useForm, useWatch } from "react-hook-form";
import { z } from "zod";
import { zodResolver } from "@hookform/resolvers/zod";
import {
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { CalendarPlus, Plus, X } from "lucide-react";
import FullCalendar from "@fullcalendar/react";
import dayGridPlugin from "@fullcalendar/daygrid";
import timeGridPlugin from "@fullcalendar/timegrid";
import listPlugin from "@fullcalendar/list";
import interactionPlugin from "@fullcalendar/interaction";
import luxonPlugin from "@fullcalendar/luxon3";
import deLocale from "@fullcalendar/core/locales/de";
import enLocale from "@fullcalendar/core/locales/en-gb";
import { DateTime } from "luxon";
import { useAuth } from "../auth/auth-context";
import {
  permissionsQuery,
  profileQuery,
  userRolesQuery,
} from "../../lib/queries";
import {
  hasCourseJsonTransferRole,
  hasJobStaffRole,
} from "../auth/internal-capabilities";
import type {
  JsonCalendarScope,
  JsonCalendarPackage,
} from "../json-planning/contracts";
import {
  calendarAssignmentsQuery,
  calendarAssignmentStartQuery,
  privateCalendarEventsQuery,
} from "./calendar-window-api";
import type { PersonalEvent } from "../../lib/types";
import { dateTime, resolveScheduleWindow, validZone } from "../../lib/dates";
import {
  calendarCourseDetailHref,
  calendarCourseHref,
} from "../../lib/course-calendar-link";
import { useRequestKey } from "../../lib/request-key";
import { RecurrenceFields } from "../../components/recurrence-fields";
import type { RecurrenceRule } from "../../lib/recurrence";
import {
  cancelFuturePersonalEvents,
  preparePersonalSeries,
  savePersonalSeries,
  type PersonalSeriesPayload,
} from "./personal-series";
import { personalSeriesLimit } from "./personal-series-schema";
import "./personal-series-i18n";
import { mergeCursorItems } from "../../lib/cursor-rows";
import { canRetryNextPage } from "../../lib/paged-read";
import { requireOnline, useOnline } from "../../lib/online";
import { Dialog } from "../../components/ui/dialog";
import { Button } from "../../components/ui/button";
import { TimeZoneOptions } from "../../components/time-zone-options";
import { readPreference, writePreference } from "../../lib/preferences";
import { calendarEventTimeLabels } from "./display-time";
import {
  ErrorState,
  Field,
  Loading,
  NextPageError,
  Notice,
  PageHeading,
} from "../../components/common";
import { globalEventsQuery } from "./publications-api";
import { GlobalEventDetails, GlobalEventManagement } from "./publications";
import "./publications-i18n";
import "./confirmation-i18n";
import "./personal-details-i18n";
import "./filter-i18n";
import { CalendarToolbar } from "./toolbar";
import { CalendarTools } from "./tools";
import { type CalendarView, calendarViews } from "./views";
import "./calendar-toolbar.css";
import {
  calendarClickRange,
  calendarSelectionRange,
  type CalendarDraftRange,
} from "./date-selection";
import { privateMeetingHref } from "./personal-details";

/** Validate private-event form input; current server permissions and constraints remain authoritative. */

const schema = z.object({
  title: z.string().trim().min(1).max(200),
  description: z.string().max(10000),
  meeting_url: z
    .string()
    .trim()
    .max(2000)
    .refine((v) => !v || Boolean(privateMeetingHref(v))),
  starts_at: z.string().min(1),
  ends_at: z.string().min(1),
  time_zone: z.string().refine(validZone),
});

const initialEventColors = {
  personal_event_color: "#C5DDF7",
  assignment_event_color: "#C5DDF7",
  customer_event_color: "#C5DDF7",
};

/** Save or delete an own private event using zoned instants, then invalidate the actor's event query after confirmation. */
function EventForm({
  userId,
  zone,
  event,
  draftRange,
  onDone,
  onBusyChange,
  onDirtyChange,
}: {
  userId: string;
  zone: string;
  event?: PersonalEvent;
  draftRange?: CalendarDraftRange;
  onDone: (deleted?: boolean) => void;
  onBusyChange: (busy: boolean) => void;
  onDirtyChange: (dirty: boolean) => void;
}) {
  const { t, i18n } = useTranslation();
  const confirmText = useTranslation("calendarConfirmation").t;
  const detailText = useTranslation("privateCalendarDetails").t;
  const seriesText = useTranslation("personalCalendarSeries").t;
  const [confirmation, setConfirmation] = useState<"single" | "future" | null>(
    null,
  );
  const [rule, setRule] = useState<RecurrenceRule | null>(null);
  const [review, setReview] = useState<PersonalSeriesPayload | null>(null);
  const [reviewTrigger, setReviewTrigger] = useState<HTMLButtonElement | null>(
    null,
  );
  const [removeTrigger, setRemoveTrigger] = useState<HTMLButtonElement | null>(
    null,
  );
  const [invalidSeries, setInvalidSeries] = useState(false);
  const request = useRequestKey();
  const appointment = useRequestKey();
  const { session } = useAuth();
  const [initiator] = useState(session);
  async function writeAppointment(
    action: "create" | "update" | "delete",
    values?: Extract<
      Extract<JsonCalendarPackage, { scope: "personal" }>["operations"][number],
      { values: unknown }
    >["values"],
  ) {
    if (!initiator || initiator.user.id !== userId)
      throw new Error("account_changed");
    let operation: Extract<
      JsonCalendarPackage,
      { scope: "personal" }
    >["operations"][number];
    if (action === "create") {
      operation = { action: "create", values: values ?? {} };
    } else {
      if (!event?.edit_version) throw new Error("event_changed");
      operation =
        action === "update"
          ? {
              action: "update",
              id: event.id,
              expected_version: event.edit_version,
              values: values ?? {},
            }
          : {
              action: "delete",
              id: event.id,
              expected_version: event.edit_version,
            };
    }
    const payload: JsonCalendarPackage = {
      format: "luminovia.calendar.commands",
      scope: "personal",
      version: 1,
      operations: [operation],
    };
    const { applyPlanningCalendar } = await import("../json-planning/api");
    try {
      const result = await applyPlanningCalendar(
        initiator,
        payload,
        appointment.forInput(JSON.stringify(payload)),
      );
      const [saved] = result.results;
      if (
        result.scope !== "personal" ||
        result.results.length !== 1 ||
        saved.action !== action ||
        (event && saved.id !== event.id) ||
        (action !== "delete" && !saved.version)
      )
        throw new Error("not_saved");
    } catch (error) {
      if (
        error &&
        typeof error === "object" &&
        "code" in error &&
        ["40001", "PT409", "42501", "revision_conflict"].includes(
          String(error.code),
        )
      )
        throw new Error("event_changed", { cause: error });
      throw error;
    }
  }
  const client = useQueryClient();
  const online = useOnline();
  const [timeError, setTimeError] = useState(false);
  // The editor uses the event's original wall times, even in another display zone.
  const localTime = (instant: string, timeZone: string) =>
    DateTime.fromISO(instant, { zone: timeZone }).toFormat(
      "yyyy-MM-dd'T'HH:mm",
    );
  const {
    register,
    handleSubmit,
    control,
    formState: { errors, isDirty, dirtyFields },
  } = useForm<z.infer<typeof schema>>({
    resolver: zodResolver(schema),
    defaultValues: event
      ? {
          title: event.title,
          time_zone: event.time_zone,
          description: event.description ?? "",
          meeting_url: event.meeting_url ?? "",
          starts_at: localTime(event.starts_at, event.time_zone),
          ends_at: localTime(event.ends_at, event.time_zone),
        }
      : {
          title: "",
          description: "",
          meeting_url: "",
          starts_at: draftRange?.starts_at ?? "",
          ends_at: draftRange?.ends_at ?? "",
          time_zone: draftRange?.time_zone ?? zone,
        },
  });
  const [startsAt, endsAt, eventZone] = useWatch({
    control,
    name: ["starts_at", "ends_at", "time_zone"],
  });
  const dirty = isDirty || rule !== null;
  useEffect(() => onDirtyChange(dirty), [dirty, onDirtyChange]);
  const save = useMutation({
    onMutate: () => onBusyChange(true),
    onSettled: () => onBusyChange(false),
    mutationFn: async (values: z.infer<typeof schema>) => {
      requireOnline();
      setTimeError(false);
      // Submit only changed fields against the original revision. The three
      // schedule fields are one unit, since the times are interpreted in the zone.
      const scheduleEdited =
        !event ||
        dirtyFields.starts_at ||
        dirtyFields.ends_at ||
        dirtyFields.time_zone;
      const schedule = scheduleEdited
        ? resolveScheduleWindow(values, event)
        : null;
      if (scheduleEdited && !schedule) {
        setTimeError(true);
        throw new Error("invalid_time");
      }
      const payload = {
        ...((!event || dirtyFields.title) && { title: values.title }),
        ...((!event || dirtyFields.description) && {
          description: values.description,
        }),
        ...((!event || dirtyFields.meeting_url) && {
          meeting_url: values.meeting_url,
        }),
        ...(schedule && { ...schedule, time_zone: values.time_zone }),
      };
      await writeAppointment(event ? "update" : "create", payload);
    },
    onError: async (error) => {
      if (error instanceof Error && error.message === "event_changed")
        await client.invalidateQueries({ queryKey: ["events", userId] });
    },
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: ["events", userId] });
      onDone();
    },
  });
  const saveSeries = useMutation({
    onMutate: () => onBusyChange(true),
    onSettled: () => onBusyChange(false),
    mutationFn: async (payload: PersonalSeriesPayload) => {
      requireOnline();
      return savePersonalSeries(
        request.forInput(JSON.stringify(payload)),
        payload,
      );
    },
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: ["events", userId] });
      onDone();
    },
  });
  const remove = useMutation({
    onMutate: () => onBusyChange(true),
    onSettled: () => onBusyChange(false),
    mutationFn: async (scope: "single" | "future") => {
      requireOnline();
      if (scope === "future" && event?.recurrence_series_id)
        return cancelFuturePersonalEvents(event.recurrence_series_id);
      if (!event) throw new Error("No event selected");
      await writeAppointment("delete");
    },
    onError: async (error) => {
      if (error instanceof Error && error.message === "event_changed")
        await client.invalidateQueries({ queryKey: ["events", userId] });
    },
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: ["events", userId] });
      onDone(true);
    },
  });
  const busy = save.isPending || remove.isPending || saveSeries.isPending;
  const prepare = (values: z.infer<typeof schema>) => {
    if (busy || !online || (event && !isDirty)) return;
    if (!rule || event) {
      save.mutate(values);
      return;
    }
    setInvalidSeries(false);
    save.reset();
    saveSeries.reset();
    try {
      setReview(preparePersonalSeries(values, rule));
    } catch {
      setInvalidSeries(true);
    }
  };
  return (
    <form onSubmit={handleSubmit(prepare)} noValidate>
      <Field id="event-title" label={t("title")} error={Boolean(errors.title)}>
        <input id="event-title" disabled={busy} {...register("title")} />
      </Field>
      <Field
        id="event-description"
        label={detailText("description")}
        error={Boolean(errors.description)}
      >
        <textarea
          id="event-description"
          disabled={busy}
          rows={4}
          maxLength={10000}
          {...register("description")}
        />
      </Field>
      <Field
        id="event-meeting"
        label={detailText("meetingUrl")}
        error={Boolean(errors.meeting_url)}
      >
        <input
          id="event-meeting"
          disabled={busy}
          type="url"
          maxLength={2000}
          {...register("meeting_url")}
        />
      </Field>
      {event?.meeting_url && privateMeetingHref(event.meeting_url) && (
        <p>
          <a
            href={privateMeetingHref(event.meeting_url)!}
            target="_blank"
            rel="noopener noreferrer"
          >
            {detailText("openMeeting")}
          </a>
        </p>
      )}
      <p>{detailText("hint")}</p>
      <div className="form-row">
        <Field
          id="event-start"
          label={t("start")}
          error={Boolean(errors.starts_at)}
        >
          <input
            id="event-start"
            disabled={busy}
            type="datetime-local"
            {...register("starts_at")}
          />
        </Field>
        <Field id="event-end" label={t("end")} error={Boolean(errors.ends_at)}>
          <input
            id="event-end"
            disabled={busy}
            type="datetime-local"
            {...register("ends_at")}
          />
        </Field>
      </div>
      <Field
        id="event-zone"
        label={t("timezone")}
        error={Boolean(errors.time_zone)}
      >
        <select disabled={busy} {...register("time_zone")}>
          <TimeZoneOptions current={event?.time_zone ?? zone} />
        </select>
      </Field>
      {!event && (
        <RecurrenceFields
          anchor={{ starts_at: startsAt, ends_at: endsAt }}
          zone={eventZone}
          value={rule}
          onChange={(next) => {
            setRule(next);
            setInvalidSeries(false);
          }}
          max={personalSeriesLimit}
          disabled={busy}
        />
      )}
      {invalidSeries && <Notice kind="error">{seriesText("invalid")}</Notice>}
      {event?.recurrence_series_id && <p>{seriesText("occurrence")}</p>}
      {save.isError && (
        <Notice kind="error">
          {save.error instanceof Error && save.error.message === "event_changed"
            ? detailText("changed")
            : t(timeError ? "invalidTime" : "error")}
        </Notice>
      )}
      <div className="form-actions">
        <Button
          ref={setReviewTrigger}
          disabled={!online || busy || Boolean(event && !isDirty)}
        >
          {rule && !event ? seriesText("review") : t("saveEvent")}
        </Button>
        {event && (
          <Button
            type="button"
            variant="danger"
            disabled={!online || busy}
            onClick={(event) => {
              setRemoveTrigger(event.currentTarget);
              remove.reset();
              setConfirmation("single");
            }}
          >
            {t("deleteEvent")}
          </Button>
        )}
        {event?.recurrence_series_id && (
          <Button
            type="button"
            variant="danger"
            disabled={!online || busy}
            onClick={(event) => {
              setRemoveTrigger(event.currentTarget);
              remove.reset();
              setConfirmation("future");
            }}
          >
            {seriesText("cancelFuture")}
          </Button>
        )}
      </div>
      <Dialog
        open={review !== null}
        onOpenChange={(next) => {
          if (!next && !saveSeries.isPending) setReview(null);
        }}
        closeDisabled={saveSeries.isPending}
        returnFocusTo={reviewTrigger}
        title={seriesText("review")}
        description={seriesText("reviewHint")}
      >
        {review && (
          <>
            <ol>
              {review.p_occurrences.map((slot) => (
                <li key={slot.starts_at}>
                  {dateTime(slot.starts_at, i18n.language, review.p_time_zone)}
                  {" – "}
                  {dateTime(slot.ends_at, i18n.language, review.p_time_zone)}
                </li>
              ))}
            </ol>
            {saveSeries.isError && (
              <Notice kind="error">
                {seriesText(
                  (saveSeries.error as { code?: string })?.code === "23P01"
                    ? "conflict"
                    : "failed",
                )}
              </Notice>
            )}
            <div className="form-actions">
              <Button
                type="button"
                variant="secondary"
                disabled={saveSeries.isPending}
                onClick={() => setReview(null)}
              >
                {t("cancel")}
              </Button>
              <Button
                type="button"
                disabled={!online || saveSeries.isPending}
                onClick={() => saveSeries.mutate(review)}
              >
                {seriesText("save")}
              </Button>
            </div>
          </>
        )}
      </Dialog>
      <Dialog
        open={confirmation !== null}
        onOpenChange={(next) => {
          if (!next && !remove.isPending) setConfirmation(null);
        }}
        closeDisabled={remove.isPending}
        returnFocusTo={removeTrigger}
        title={
          confirmation === "future"
            ? seriesText("cancelTitle")
            : confirmText("deleteTitle")
        }
        description={
          confirmation === "future"
            ? seriesText("cancelHint")
            : confirmText("deleteDescription")
        }
      >
        <p>{event?.title}</p>
        {remove.isError && (
          <Notice kind="error">
            {remove.error instanceof Error &&
            remove.error.message === "event_changed"
              ? detailText("changed")
              : confirmation === "future"
                ? seriesText("cancelFailed")
                : confirmText("deleteFailed")}
          </Notice>
        )}
        <div className="form-actions">
          <Button
            type="button"
            variant="secondary"
            disabled={remove.isPending}
            onClick={() => setConfirmation(null)}
          >
            {t("cancel")}
          </Button>
          <Button
            type="button"
            variant="danger"
            disabled={!online || remove.isPending}
            onClick={() => {
              if (confirmation) remove.mutate(confirmation);
            }}
          >
            {confirmation === "future"
              ? seriesText("cancelFuture")
              : t("deleteEvent")}
          </Button>
        </div>
      </Dialog>
    </form>
  );
}

// FullCalendar resets its options on every React update. Stable props keep
// transient toolbar and dialog state from rebuilding the grid.
const CalendarGrid = memo(FullCalendar);
const calendarPlugins = [
  dayGridPlugin,
  timeGridPlugin,
  listPlugin,
  interactionPlugin,
  luxonPlugin,
];
const emptyMetadata = {
  customerKey: "",
  customerName: "",
  topics: [] as { id: string; label_de: string; label_en: string }[],
  lecturers: [] as { id: string; display_name: string }[],
};

function adjustDayCell({ el }: DayCellMountArg) {
  el.removeAttribute("aria-labelledby");
}

function adjustCalendarEvent({ el, event }: EventMountArg) {
  if (event.url || event.extendedProps.kind === "assignment") return;
  // FullCalendar activates href-less anchors with Enter/Space.
  const target = el.matches("a")
    ? el
    : el.querySelector(".fc-list-event-title a");
  target?.setAttribute("role", "button");
}

type PersonalEditorDraft = {
  event?: PersonalEvent;
  range?: CalendarDraftRange;
};

const noCalendarWindow = { from: "", to: "" };

/** Combine separately authorized calendar sources and display them in the selected IANA zone. */
const CalendarPlanningTool = lazy(() =>
  import("../json-planning/calendar-tool").then(({ CalendarPlanningTool }) => ({
    default: CalendarPlanningTool,
  })),
);

export function CalendarPage() {
  const { t, i18n } = useTranslation();
  const confirmText = useTranslation("calendarConfirmation").t;
  const filterText = useTranslation("calendarFilter").t;
  const [search, setSearch] = useState("");
  const searchField = useRef<HTMLInputElement>(null);
  const [eventType, setEventType] = useState("all");
  const [customer, setCustomer] = useState("");
  const [topicIds, setTopicIds] = useState<string[]>([]);
  const [topicChoice, setTopicChoice] = useState("");
  const topicField = useRef<HTMLSelectElement>(null);
  const calendarRef = useRef<FullCalendar>(null);
  const [calendarTitle, setCalendarTitle] = useState("");
  const [calendarView, setCalendarView] = useState<CalendarView>(() =>
    window.innerWidth < 700 ? "listMonth" : "dayGridMonth",
  );
  const [calendarParams] = useSearchParams();
  const { hash, search: routeSearch } = useLocation();
  const navigate = useNavigate();
  const [planningCourse, setPlanningCourse] = useState(false);
  const [teachingDate, setTeachingDate] = useState("");
  const { session } = useAuth();
  const profile = useQuery(profileQuery(session!.user.id));
  const calendarColors = useQuery(calendarColorsQuery(session!.user.id));
  const actor = session!.user.id;
  const roles = useQuery(userRolesQuery(actor));
  const assignment = calendarParams.get("assignment");
  const [global, setGlobal] = useState(false);
  const publicationText = useTranslation("calendarPublications").t;
  const permissions = useQuery(permissionsQuery(session!.user.id));
  const online = useOnline();
  const displayZonePreference = `calendar-display-zone.${actor}` as const;
  const [displayZone, setDisplayZone] = useState(() => {
    const saved = readPreference(displayZonePreference);
    return saved && validZone(saved) ? saved : "";
  });
  const accountZone = profile.data?.time_zone ?? "";
  const profileZone = validZone(accountZone) ? accountZone : "Europe/Berlin";
  const zone = displayZone || profileZone;
  const gridKey = `${zone}/${assignment ?? ""}`;
  const [visibleWindow, setVisibleWindow] = useState<{
    gridKey: string;
    range: typeof noCalendarWindow;
  }>();
  const rangeReady = visibleWindow?.gridKey === gridKey;
  const range = rangeReady ? visibleWindow.range : noCalendarWindow;
  const assignmentStartOptions = calendarAssignmentStartQuery(
    actor,
    assignment,
  );
  const assignmentStart = useQuery(assignmentStartOptions);
  const assignmentUnavailable =
    assignment !== null &&
    (!assignmentStartOptions.enabled ||
      (assignmentStart.isSuccess && assignmentStart.data === null));
  const waitingForAnchor =
    (assignmentStartOptions.enabled && assignmentStart.isPending) ||
    // A pinned display zone already determines the exact visible window.
    (online && !displayZone && profile.isPending);
  // The grid is authoritative for the actual interval, including the extra
  // days in the month view. An old window still in state after a zone or
  // assignment jump must not trigger another read for the new grid.
  const readWindow = rangeReady && !waitingForAnchor;
  const personal = useQuery({
    ...privateCalendarEventsQuery(actor, range),
    enabled: !global && readWindow,
  });
  const assignments = useQuery({
    ...calendarAssignmentsQuery(actor, range, false),
    enabled: !global && readWindow,
  });
  const assignmentRows = assignments.isError ? undefined : assignments.data;
  const jobOptions = useMemo(
    () =>
      assignmentCalendarMetadataQuery(
        actor,
        (assignmentRows ?? []).map(({ job_claims }) => job_claims.job_id),
      ),
    [actor, assignmentRows],
  );
  const jobs = useQuery({
    ...jobOptions,
    enabled: !global && readWindow && jobOptions.enabled,
  });
  const publicRuns = useQuery({
    ...calendarCourseRunsQuery(actor, range.from, range.to),
    enabled: global && readWindow,
    staleTime: 15_000,
    refetchOnWindowFocus: true,
  });
  const globals = useInfiniteQuery({
    ...globalEventsQuery(actor, range.from, range.to),
    enabled: global && readWindow,
  });
  const [globalID, setGlobalID] = useState<string | null>(null);
  const retryGlobalPage = canRetryNextPage(globals);
  const globalsFailed = globals.isError && !retryGlobalPage;
  const calendarPages = globals.data?.pages;
  const globalRows = useMemo(
    () =>
      globalsFailed
        ? []
        : mergeCursorItems(calendarPages, { preferLast: true }),
    [calendarPages, globalsFailed],
  );
  const visibleRange = useRef<typeof visibleWindow>(undefined);
  const handleDatesSet = useCallback(
    (info: DatesSetArg) => {
      if (info.view?.title) setCalendarTitle(info.view.title);
      if (calendarViews.includes(info.view?.type as CalendarView))
        setCalendarView(info.view.type as CalendarView);
      const next = {
        gridKey,
        range: {
          from: info.start.toISOString(),
          to: info.end.toISOString(),
        },
      };
      // Locale/view options can rebuild FullCalendar's DateProfile without moving
      // its instants. Preserve the captured detail and query key for those signals.
      if (
        visibleRange.current?.gridKey === gridKey &&
        visibleRange.current.range.from === next.range.from &&
        visibleRange.current.range.to === next.range.to
      )
        return;
      // Update synchronously: multiple navigation callbacks can precede a render.
      visibleRange.current = next;
      setVisibleWindow(next);
      setGlobalID(null);
    },
    [gridKey, setVisibleWindow],
  );
  const activeGlobal = globalRows.find((event) => event.id === globalID);
  const [open, setOpen] = useState(false);
  const [eventBusy, setEventBusy] = useState(false);
  const [eventDirty, setEventDirty] = useState(false);
  const [eventFormEpoch, setEventFormEpoch] = useState(0);
  const [editorDraft, setEditorDraft] = useState<PersonalEditorDraft>({});
  const selected = editorDraft.event;
  const [globalDraft, setGlobalDraft] = useState<CalendarDraftRange>();
  const canManageGlobal =
    !permissions.isError &&
    permissions.data?.includes("courses.manage") === true;
  const jsonScopes: JsonCalendarScope[] = ["personal"];
  if (roles.isSuccess && hasJobStaffRole(roles.data))
    jsonScopes.push("availability");
  if (canManageGlobal) jsonScopes.push("global");
  if (globalDraft && !canManageGlobal) setGlobalDraft(undefined);
  // FullCalendar can emit drag and click for the same ending pointer event.
  const selectedPointer = useRef<Event>(null);
  const clearGridSelection = useCallback(() => {
    calendarRef.current?.getApi().unselect();
  }, []);
  const closeGlobalDraft = useCallback(() => {
    setGlobalDraft(undefined);
    clearGridSelection();
  }, [clearGridSelection]);
  const [discardAction, setDiscardAction] = useState<
    { kind: "close" } | { kind: "event"; draft: PersonalEditorDraft } | null
  >(null);
  const blocker = useBlocker(
    ({ currentLocation, nextLocation }) =>
      open &&
      (eventDirty || eventBusy) &&
      (currentLocation.pathname !== nextLocation.pathname ||
        currentLocation.search !== nextLocation.search ||
        currentLocation.hash !== nextLocation.hash),
  );
  const openPersonalEditor = useCallback(
    (draft: PersonalEditorDraft) => {
      if (eventBusy) return;
      if (open && eventDirty) {
        setDiscardAction({ kind: "event", draft });
        return;
      }
      setEditorDraft(draft);
      setEventDirty(false);
      setEventFormEpoch((value) => value + 1);
      setOpen(true);
    },
    [eventBusy, eventDirty, open],
  );
  const cancelDiscard = () => {
    setDiscardAction(null);
    if (blocker.state === "blocked") blocker.reset();
  };
  const applyDiscardAction = () => {
    if (eventBusy) return;
    if (blocker.state === "blocked") {
      setDiscardAction(null);
      setEventDirty(false);
      blocker.proceed();
      return;
    }
    if (!discardAction) return;
    const action = discardAction;
    setDiscardAction(null);
    setEventDirty(false);
    if (action.kind === "event") {
      setEventFormEpoch((value) => value + 1);
      setEditorDraft(action.draft);
      setOpen(true);
    } else {
      setOpen(false);
      clearGridSelection();
    }
  };
  useEffect(() => {
    if (!open || (!eventDirty && !eventBusy)) return;
    const beforeUnload = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", beforeUnload);
    return () => {
      window.removeEventListener("beforeunload", beforeUnload);
    };
  }, [open, eventDirty, eventBusy]);
  const [message, setMessage] = useState("");
  const [viewAnchor, setViewAnchor] = useState<{
    assignment: string | null;
    date: string;
  }>();
  function currentCalendarDate() {
    const api = calendarRef.current?.getApi();
    // FullCalendar only omits time at midnight. Keep its display-zone date
    // without passing an offset-bearing instant to a native date input.
    return api?.formatIso(api.getDate()).split("T")[0];
  }
  if (viewAnchor && viewAnchor.assignment !== assignment)
    setViewAnchor(undefined);
  const personalRows = personal.isError ? undefined : personal.data;
  const resolvingAssignments = jobOptions.enabled && jobs.isPending;
  const jobsById = useMemo(
    () => new Map(jobs.isError ? [] : jobs.data?.map((job) => [job.id, job])),
    [jobs.data, jobs.isError],
  );
  const palette = calendarColors.data ?? defaultCalendarColors;
  // Version zero denotes an untouched account. Keep saved palette choices exact.
  const colors = palette.version === 0 ? initialEventColors : palette;
  const events = useMemo(
    () =>
      global
        ? [
            ...globalRows.map((e) => ({
              id: e.id,
              title: e.title,
              start: e.starts_at,
              end: e.ends_at,
              display: "block",
              color: "#1749b5",
              textColor: "#ffffff",
              extendedProps: { kind: "global", ...emptyMetadata },
            })),
            ...(publicRuns.isError ? [] : (publicRuns.data ?? [])).flatMap(
              (run) => {
                const template = run.course_templates;
                const customerCreated = Boolean(run.organisation_id);
                const customerName = run.organisations?.name ?? "";
                const courseTopics =
                  template?.course_template_topics.flatMap(({ topics }) =>
                    topics ? [topics] : [],
                  ) ?? [];
                const lecturers = run.lecturers ?? [];
                return run.course_sessions.map((s) => ({
                  id: `course-${s.id}`,
                  title: template?.title ?? t("courses"),
                  start: s.starts_at,
                  end: s.ends_at,
                  display: "block",
                  color: customerCreated
                    ? colors.customer_event_color
                    : colors.assignment_event_color,
                  textColor: "#17283a",
                  url: calendarCourseDetailHref(run.id),
                  extendedProps: {
                    kind: "course",
                    timeZone: run.time_zone,
                    customerCreated,
                    customerKey: run.organisation_id ?? "",
                    customerName,
                    topics: courseTopics,
                    lecturers,
                  },
                }));
              },
            ),
          ]
        : [
            ...(personalRows ?? []).map((e) => ({
              id: e.id,
              title: e.title,
              start: e.starts_at,
              end: e.ends_at,
              display: "block",
              color: colors.personal_event_color,
              textColor: "#17283a",
              extendedProps: { kind: "private", ...emptyMetadata },
            })),
            ...(assignmentRows ?? []).map((session) => {
              const jobId = session.job_claims.job_id;
              const job = jobsById.get(jobId);
              const courseRunId = job?.course_run_id ?? null;
              const customerKey =
                job?.organisation_id ??
                (job?.organisation_name ? `name:${job.organisation_name}` : "");
              const customerCreated = Boolean(customerKey);
              return {
                id: session.id,
                title: job?.title ?? t("assignment"),
                start: session.starts_at,
                end: session.ends_at,
                display: "block",
                color: customerCreated
                  ? colors.customer_event_color
                  : colors.assignment_event_color,
                textColor: "#17283a",
                // Keep the time block visible without a misleading job link
                // until metadata distinguishes a course from a standalone job.
                interactive: !resolvingAssignments,
                url: resolvingAssignments
                  ? undefined
                  : courseRunId
                    ? calendarCourseDetailHref(courseRunId)
                    : `/jobs/${encodeURIComponent(jobId)}`,
                extendedProps: {
                  kind: "assignment",
                  courseRunId,
                  customerCreated,
                  customerKey,
                  customerName: job?.organisation_name ?? "",
                  topics: job?.topics ?? [],
                  lecturers: [] as { id: string; display_name: string }[],
                },
              };
            }),
          ],
    [
      global,
      globalRows,
      publicRuns.data,
      publicRuns.isError,
      personalRows,
      assignmentRows,
      jobsById,
      resolvingAssignments,
      colors,
      t,
    ],
  );
  // FullCalendar's grid stores civil times internally. Retain the exact source
  // instants to label events in a repeated hour with separate UTC offsets.
  const { sourceEvents, customers, eventTopics } = useMemo(() => {
    const sourceEvents = new Map<string, (typeof events)[number]>();
    const customers = new Map<string, string>();
    const eventTopics = new Map<
      string,
      (typeof emptyMetadata.topics)[number]
    >();
    for (const event of events) {
      sourceEvents.set(event.id, event);
      const { customerKey, customerName, topics } = event.extendedProps;
      if (customerName) customers.set(customerKey, customerName);
      for (const topic of topics) eventTopics.set(topic.id, topic);
    }
    return { sourceEvents, customers, eventTopics };
  }, [events]);
  const language = i18n.language;
  const german = language.startsWith("de");
  const { customerOptions, topicOptions } = useMemo(
    () => ({
      customerOptions: [...customers].sort((a, b) =>
        a[1].localeCompare(b[1], language),
      ),
      topicOptions: [...eventTopics.values()].sort((a, b) =>
        (german ? a.label_de : a.label_en).localeCompare(
          german ? b.label_de : b.label_en,
          language,
        ),
      ),
    }),
    [customers, eventTopics, german, language],
  );
  const searchTerm = useDeferredValue(search.trim()).toLocaleLowerCase(
    language,
  );
  const searching = searchTerm.length > 0;
  const selectedTopics = useMemo(() => new Set(topicIds), [topicIds]);
  const availableTopics = topicOptions.filter(
    (topic) => !selectedTopics.has(topic.id),
  );
  const pendingTopic = availableTopics.some((topic) => topic.id === topicChoice)
    ? topicChoice
    : "";
  const customerUnavailable = Boolean(customer && !customers.has(customer));
  const activeFilterCount =
    Number(Boolean(customer)) +
    topicIds.length +
    Number(Boolean(search.trim())) +
    Number(eventType !== "all");
  const filtersActive = activeFilterCount > 0;
  const filtersReady = global
    ? publicRuns.isSuccess && !globals.isPending && !globalsFailed
    : !waitingForAnchor &&
      personal.isSuccess &&
      assignments.isSuccess &&
      (!jobOptions.enabled || jobs.isSuccess);
  const filteredEvents = useMemo(() => {
    if (eventType === "all" && !customer && !selectedTopics.size) return events;
    return events.filter(
      (event) =>
        (eventType === "all" || event.extendedProps.kind === eventType) &&
        (!customer || event.extendedProps.customerKey === customer) &&
        (!selectedTopics.size ||
          event.extendedProps.topics.some((topic) =>
            selectedTopics.has(topic.id),
          )),
    );
  }, [events, eventType, customer, selectedTopics]);
  // Ordinary calendar browsing does no search preparation. While searching,
  // reuse title normalization until the authorized event snapshot, filters or
  // interface language change.
  const searchableEvents = useMemo(
    () =>
      searching
        ? filteredEvents.map((event) => ({
            event,
            title: event.title.toLocaleLowerCase(language),
          }))
        : null,
    [filteredEvents, language, searching],
  );
  const visibleEvents = useMemo(() => {
    if (!searchableEvents) return filteredEvents;
    const matching: typeof filteredEvents = [];
    for (const { event, title } of searchableEvents) {
      if (title.includes(searchTerm)) matching.push(event);
    }
    return matching;
  }, [filteredEvents, searchableEvents, searchTerm]);
  const weekView = calendarView === "timeGridWeek";
  const scopeAllowsSelection = !global || canManageGlobal;
  const gridSelectionEnabled =
    scopeAllowsSelection && online && !open && !globalDraft;
  const planCalendarCourse = useCallback(
    (range: CalendarDraftRange, allDay: boolean) => {
      const date = range.starts_at.slice(0, 10);
      void navigate(
        calendarCourseHref(
          allDay
            ? { ...range, starts_at: `${date}T09:00`, ends_at: `${date}T17:00` }
            : range,
        ),
      );
    },
    [navigate],
  );
  const openGridSelection = useCallback(
    (range: CalendarDraftRange, allDay: boolean) => {
      if (planningCourse && canManageGlobal) planCalendarCourse(range, allDay);
      else if (global) setGlobalDraft(range);
      else openPersonalEditor({ range });
    },
    [
      canManageGlobal,
      global,
      openPersonalEditor,
      planCalendarCourse,
      planningCourse,
    ],
  );
  const handleSelect = useCallback(
    (info: DateSelectArg) => {
      if (!gridSelectionEnabled) return;
      selectedPointer.current = info.jsEvent ?? null;
      openGridSelection(
        calendarSelectionRange(info.startStr, info.endStr, info.allDay, zone),
        info.allDay,
      );
    },
    [gridSelectionEnabled, openGridSelection, zone],
  );
  const handleDateClick = useCallback(
    (info: DateClickArg) => {
      if (!gridSelectionEnabled || selectedPointer.current === info.jsEvent)
        return;
      openGridSelection(
        calendarClickRange(info.dateStr, info.allDay, zone),
        info.allDay,
      );
    },
    [gridSelectionEnabled, openGridSelection, zone],
  );
  const handleEventClick = useCallback(
    (info: EventClickArg) => {
      const { url, extendedProps } = info.event;
      const click = info.jsEvent;
      // Keep native links for new-tab gestures. Ordinary activation uses the
      // app router, so the shell and its current session stay mounted.
      if (
        url &&
        (extendedProps.kind === "course" ||
          extendedProps.kind === "assignment") &&
        !click.defaultPrevented &&
        click.button === 0 &&
        !click.ctrlKey &&
        !click.metaKey &&
        !click.shiftKey &&
        !click.altKey
      ) {
        click.preventDefault();
        void navigate(url, {
          state: {
            orderOrigin: { pathname: "/calendar", search: routeSearch },
            courseRunId: extendedProps.courseRunId,
          },
        });
        return;
      }
      if (extendedProps.kind === "global") {
        info.jsEvent.preventDefault();
        setGlobalID(info.event.id);
      }
      if (extendedProps.kind === "private") {
        const next = personalRows?.find((event) => event.id === info.event.id);
        if (next) openPersonalEditor({ event: next });
      }
    },
    [navigate, openPersonalEditor, personalRows, routeSearch],
  );
  const eventTimeLabel = useMemo(
    () => calendarEventTimeLabels(sourceEvents, zone, language),
    [sourceEvents, zone, language],
  );
  const showEventContent = useCallback(
    ({ event, timeText, view }: EventContentArg) => {
      const label = eventTimeLabel(event.id);
      const lecturers = (
        (event.extendedProps.lecturers as
          { id: string; display_name: string }[] | undefined) ?? []
      )
        .map((lecturer) => lecturer.display_name)
        .filter(Boolean)
        .join(", ");
      if (!label && !lecturers) return true;
      return (
        <>
          {!view?.type?.startsWith("list") && (label || timeText) && (
            <div className="fc-event-time">{label || timeText}</div>
          )}
          <div className="fc-event-title">{event.title}</div>
          {lecturers && <div className="fc-event-lecturer">{lecturers}</div>}
        </>
      );
    },
    [eventTimeLabel],
  );
  return (
    <>
      <PageHeading
        title={global ? filterText("courseCalendar") : t("calendar")}
        description={global ? undefined : t("privateNote")}
      />
      {assignmentStart.isError && (
        <ErrorState
          error={assignmentStart.error}
          retry={() => void assignmentStart.refetch()}
        />
      )}
      {assignmentUnavailable && (
        <Notice>
          <span>{filterText("assignmentUnavailable")}</span>{" "}
          <Button
            type="button"
            variant="ghost"
            onClick={() => {
              const next = new URLSearchParams(calendarParams);
              next.delete("assignment");
              void navigate(
                { search: next.toString(), hash },
                { replace: true },
              );
            }}
          >
            {filterText("dismissAssignmentLink")}
          </Button>
        </Notice>
      )}
      {message && <Notice>{message}</Notice>}
      <div className="panel calendar-panel">
        <CalendarToolbar
          title={
            calendarTitle ||
            DateTime.now()
              .setZone(zone)
              .setLocale(i18n.language)
              .toFormat("LLLL yyyy")
          }
          view={calendarView}
          waitingForDate={waitingForAnchor}
          getDate={currentCalendarDate}
          onGoToDate={(date) => calendarRef.current?.getApi().gotoDate(date)}
          onNavigate={(direction) => {
            const api = calendarRef.current?.getApi();
            if (direction === "prev") api?.prev();
            else if (direction === "next") api?.next();
            else api?.today();
          }}
          onView={(view) => {
            calendarRef.current?.getApi().changeView(view);
          }}
        />
        <div className="calendar-utilities">
          {(!global || canManageGlobal) && (
            <div className="calendar-heading-actions">
              {!global && (
                <Button
                  onClick={() => openPersonalEditor({})}
                  disabled={!online}
                >
                  <Plus size={18} />
                  {t("addEvent")}
                </Button>
              )}
              {canManageGlobal && (
                <Button
                  variant="secondary"
                  type="button"
                  disabled={!online}
                  aria-expanded={planningCourse}
                  aria-controls="calendar-course-plan"
                  onClick={() => {
                    setPlanningCourse(!planningCourse);
                    clearGridSelection();
                  }}
                >
                  <CalendarPlus size={18} aria-hidden="true" />
                  {filterText("planCourse")}
                </Button>
              )}
            </div>
          )}
          <DismissiblePanel className="calendar-filter-menu">
            <summary>
              {filterText("filters")}
              {filtersActive && (
                <span className="calendar-filter-count">
                  {filterText("activeFilters", { count: activeFilterCount })}
                </span>
              )}
            </summary>
            <div className="calendar-filters">
              <Field id="calendar-customer" label={filterText("customer")}>
                <select
                  id="calendar-customer"
                  value={customerUnavailable ? "unavailable" : customer}
                  onChange={(event) => setCustomer(event.target.value)}
                >
                  <option value="">{filterText("allCustomers")}</option>
                  {/* Report the active filter without putting a previously authorised
                  name in the DOM. Some legacy company keys include that name. */}
                  {customerUnavailable && (
                    <option value="unavailable" disabled>
                      {filterText("unavailableCustomer")}
                    </option>
                  )}
                  {customerOptions.map(([id, name]) => (
                    <option key={id} value={id}>
                      {name}
                    </option>
                  ))}
                </select>
              </Field>
              <div className="calendar-topic-choice">
                <Field id="calendar-topic" label={filterText("topics")}>
                  <select
                    id="calendar-topic"
                    ref={topicField}
                    value={pendingTopic}
                    onChange={(event) => setTopicChoice(event.target.value)}
                  >
                    <option value="">{filterText("chooseTopic")}</option>
                    {availableTopics.map((topic) => (
                      <option key={topic.id} value={topic.id}>
                        {german ? topic.label_de : topic.label_en}
                      </option>
                    ))}
                  </select>
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={!pendingTopic}
                    aria-label={filterText("addTopic")}
                    onClick={() => {
                      if (!pendingTopic) return;
                      setTopicIds((current) => [...current, pendingTopic]);
                      setTopicChoice("");
                      topicField.current?.focus();
                    }}
                  >
                    {filterText("add")}
                  </Button>
                </Field>
              </div>
              <Field id="calendar-search" label={filterText("search")}>
                <input
                  id="calendar-search"
                  ref={searchField}
                  type="search"
                  value={search}
                  onChange={(event) => setSearch(event.target.value)}
                />
              </Field>
              <Field id="calendar-event-type" label={filterText("type")}>
                <select
                  id="calendar-event-type"
                  value={eventType}
                  onChange={(event) => setEventType(event.target.value)}
                >
                  <option value="all">{filterText("all")}</option>
                  {(global
                    ? ["global", "course"]
                    : ["private", "assignment"]
                  ).map((kind) => (
                    <option key={kind} value={kind}>
                      {filterText(kind)}
                    </option>
                  ))}
                </select>
              </Field>
            </div>
            {topicIds.length > 0 && (
              <div
                className="calendar-topic-tags"
                aria-label={filterText("selectedTopics")}
              >
                {topicIds.map((id) => {
                  const topic = eventTopics.get(id);
                  const label = topic
                    ? i18n.language.startsWith("de")
                      ? topic.label_de
                      : topic.label_en
                    : filterText("unavailableTopic");
                  return (
                    <Button
                      key={id}
                      type="button"
                      variant="secondary"
                      size="sm"
                      aria-label={filterText("removeTopic", { topic: label })}
                      onClick={() => {
                        setTopicIds((current) =>
                          current.filter((value) => value !== id),
                        );
                        topicField.current?.focus();
                      }}
                    >
                      {label}
                      <X size={14} aria-hidden="true" />
                    </Button>
                  );
                })}
              </div>
            )}
            <div className="calendar-filter-summary">
              <p>{filterText("scope")}</p>
              {filtersActive && (
                <Button
                  type="button"
                  variant="ghost"
                  onClick={() => {
                    setCustomer("");
                    setTopicIds([]);
                    setTopicChoice("");
                    setSearch("");
                    setEventType("all");
                    searchField.current?.focus();
                  }}
                >
                  {filterText("clear")}
                </Button>
              )}
            </div>
          </DismissiblePanel>
          <CalendarTools
            key={actor}
            actor={actor}
            zone={zone}
            profileZone={profileZone}
            displayZone={displayZone}
            onChangeZone={(nextZone) => {
              const date = currentCalendarDate();
              if (date) setViewAnchor({ assignment, date });
              setDisplayZone(nextZone);
              writePreference(displayZonePreference, nextZone);
            }}
            showingCourses={global}
            jsonAction={
              online &&
              session && (
                <Suspense fallback={null}>
                  <CalendarPlanningTool
                    session={session}
                    scopes={jsonScopes}
                    initialScope={
                      global && canManageGlobal ? "global" : "personal"
                    }
                    canManagePlatform={
                      roles.isSuccess && hasCourseJsonTransferRole(roles.data)
                    }
                    zone={zone}
                  />
                </Suspense>
              )
            }
            onToggleCourses={() => {
              if (global) closeGlobalDraft();
              else clearGridSelection();
              setGlobal(!global);
              setEventType("all");
              setCustomer("");
              setTopicIds([]);
              setTopicChoice("");
            }}
          />
          <CalendarInvitationOverview actor={session!.user.id} />
        </div>
        {canManageGlobal && (
          <section
            id="calendar-course-plan"
            className="calendar-course-plan"
            aria-label={filterText("planCourse")}
            hidden={!planningCourse}
          >
            <form
              onSubmit={(event) => {
                event.preventDefault();
                if (teachingDate && online)
                  planCalendarCourse(
                    calendarClickRange(teachingDate, true, zone),
                    true,
                  );
              }}
            >
              <Field
                id="calendar-course-date"
                label={filterText("teachingDate")}
              >
                <input
                  id="calendar-course-date"
                  type="date"
                  value={teachingDate}
                  onChange={(event) =>
                    setTeachingDate(event.currentTarget.value)
                  }
                  required
                />
              </Field>
              <Button type="submit" variant="secondary" disabled={!online}>
                {filterText("openCourseDraft")}
              </Button>
            </form>
            {scopeAllowsSelection && online && calendarView !== "listMonth" && (
              <p className="calendar-selection-help">
                {filterText("selectCoursePeriod")}
              </p>
            )}
          </section>
        )}
        {filtersActive && filtersReady && visibleEvents.length === 0 && (
          <p className="calendar-selection-help" role="status">
            {filterText("noFilterMatches")}
          </p>
        )}
        {scopeAllowsSelection &&
          online &&
          calendarView !== "listMonth" &&
          !(planningCourse && canManageGlobal) && (
            <p className="calendar-selection-help">
              {filterText("selectPeriod")}
            </p>
          )}
        {weekView && (
          <p
            id="calendar-week-scroll-hint"
            className="calendar-week-scroll-hint"
          >
            {filterText("scrollWeek")}
          </p>
        )}
        {!global && (
          <div aria-live="polite">
            {(waitingForAnchor ||
              personal.isPending ||
              assignments.isPending ||
              (jobOptions.enabled && jobs.isPending)) && <Loading />}
            {(personal.isError ||
              assignments.isError ||
              (jobOptions.enabled && jobs.isError)) && (
              <ErrorState
                error={personal.error ?? assignments.error ?? jobs.error}
                retry={() => {
                  if (personal.isError) void personal.refetch();
                  if (assignments.isError) void assignments.refetch();
                  if (jobOptions.enabled && jobs.isError) void jobs.refetch();
                }}
              />
            )}
          </div>
        )}
        <div
          className={weekView ? "calendar-week-grid" : undefined}
          role={weekView ? "region" : undefined}
          aria-label={weekView ? filterText("weeklyCalendar") : undefined}
          aria-describedby={weekView ? "calendar-week-scroll-hint" : undefined}
          tabIndex={weekView ? 0 : undefined}
        >
          {/* A live timezone change can collapse distinct UTC instants in a DST
            fold. Build a new date environment from the source events instead. */}
          {!waitingForAnchor && (
            <CalendarGrid
              key={gridKey}
              plugins={calendarPlugins}
              locale={german ? deLocale : enLocale}
              timeZone={zone}
              ref={calendarRef}
              initialView={calendarView}
              initialDate={
                (viewAnchor?.assignment === assignment
                  ? viewAnchor.date
                  : undefined) ??
                assignmentStart.data ??
                undefined
              }
              headerToolbar={false}
              datesSet={handleDatesSet}
              events={visibleEvents}
              height="auto"
              eventContent={showEventContent}
              dayCellDidMount={adjustDayCell}
              eventInteractive
              eventDidMount={adjustCalendarEvent}
              selectable={gridSelectionEnabled}
              selectMinDistance={6}
              selectLongPressDelay={400}
              select={handleSelect}
              dateClick={handleDateClick}
              nowIndicator
              dayMaxEvents={3}
              eventClick={handleEventClick}
            />
          )}
        </div>
      </div>
      {global && (
        <div className="global-event-public-status">
          {publicRuns.isPending && <Loading />}
          {publicRuns.isError && (
            <ErrorState
              error={publicRuns.error}
              retry={() => void publicRuns.refetch()}
            />
          )}
          {globals.isPending ? (
            <Loading />
          ) : globalsFailed ? (
            <ErrorState
              error={globals.error}
              retry={() => void globals.refetch()}
            />
          ) : (
            <>
              <p role="status">
                {publicationText("loaded", { count: globalRows.length })}
              </p>
              {retryGlobalPage ? (
                <NextPageError
                  retry={() =>
                    void globals.fetchNextPage({ cancelRefetch: false })
                  }
                  disabled={!online || globals.isFetching}
                />
              ) : (
                globals.hasNextPage && (
                  <Button
                    disabled={!online || globals.isFetching}
                    onClick={() =>
                      void globals.fetchNextPage({ cancelRefetch: false })
                    }
                  >
                    {publicationText("more")}
                  </Button>
                )
              )}
            </>
          )}
        </div>
      )}
      {global && canManageGlobal && readWindow && (
        <GlobalEventManagement
          actor={session!.user.id}
          from={range.from}
          to={range.to}
          zone={zone}
          selection={globalDraft}
          onSelectionClose={closeGlobalDraft}
        />
      )}
      {global && activeGlobal && (
        <GlobalEventDetails
          key={activeGlobal.id}
          event={activeGlobal}
          displayZone={zone}
          onClose={() => setGlobalID(null)}
        />
      )}
      <Dialog
        open={open}
        closeDisabled={eventBusy}
        onOpenChange={(next) => {
          if (eventBusy) return;
          if (!next && eventDirty) setDiscardAction({ kind: "close" });
          else {
            setOpen(next);
            if (!next) clearGridSelection();
          }
        }}
        title={t(selected ? "privateEvent" : "addEvent")}
        description={t("eventHelp")}
      >
        <EventForm
          key={`${selected?.id ?? "new"}:${eventFormEpoch}`}
          userId={session!.user.id}
          zone={zone}
          event={selected}
          draftRange={editorDraft.range}
          onBusyChange={setEventBusy}
          onDirtyChange={setEventDirty}
          onDone={(deleted) => {
            if (blocker.state === "blocked") blocker.reset();
            setEventDirty(false);
            setDiscardAction(null);
            setOpen(false);
            clearGridSelection();
            setMessage(t(deleted ? "eventDeleted" : "eventSaved"));
          }}
        />
        <Dialog
          open={discardAction !== null || blocker.state === "blocked"}
          onOpenChange={(next) => {
            if (!next) cancelDiscard();
          }}
          title={confirmText("discardTitle")}
          description={confirmText("discardDescription")}
        >
          <div className="form-actions">
            <Button type="button" variant="secondary" onClick={cancelDiscard}>
              {confirmText("keepDraft")}
            </Button>
            <Button
              type="button"
              variant="danger"
              disabled={eventBusy}
              onClick={applyDiscardAction}
            >
              {confirmText("discardDraft")}
            </Button>
          </div>
        </Dialog>
      </Dialog>
    </>
  );
}
