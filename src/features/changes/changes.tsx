/** Authenticated before/after review, explicit two-party consent and draft
 * authoring for the existing job workflow. Server snapshots own permissions and
 * transitions; this screen never confirms or applies a local optimistic change. */
import { useState } from "react";
import {
  Link,
  useNavigate,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useForm, useFieldArray, useWatch } from "react-hook-form";
import { z } from "zod";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import { ArrowLeft, GitCompareArrows, Plus, RefreshCw } from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { hasTeachingRole } from "../auth/internal-capabilities";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { AssignmentCaseActions, AssignmentCaseLog } from "./assignment-cases";
import { dateTime, zonedInstant } from "../../lib/dates";
import { useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
  TextLink,
} from "../../components/common";
import {
  changeAssignmentAction,
  changeCandidatesQuery,
  changesQuery,
  refreshAssignmentChanges,
  saveAssignmentChange,
  type AssignmentChange,
  type AssignmentSnapshot,
  type ChangeCandidate,
  type ChangeInput,
} from "./api";
import type { AssignmentChangeAction } from "./schema";
import { useRequest } from "./use-request";
import { JobDateRange } from "../jobs/session-range";
import "./i18n";
import "./changes.css";
const mutationErrorMessage = new Map([
  ["40001", "stale"],
  ["23P01", "conflict"],
  ["PT422", "sharedQuantity"],
  ["PT423", "sharedClaimDeadline"],
  ["PT409", "sharedConflict"],
  ["22023", "unsupported"],
]);
/** Map server denial/conflict codes to bilingual recoverable UI messages,
 * without publishing SQL details or implying that a rejected write succeeded. */
function MutationError({ error }: { error: unknown }) {
  const { t } = useTranslation("changes");
  const code =
    error && typeof error === "object" && "code" in error
      ? String(error.code)
      : "";
  return (
    <Notice kind="error">{t(mutationErrorMessage.get(code) ?? "error")}</Notice>
  );
}
const formSchema = z.object({
  claim: z.string().uuid(),
  reason: z.string().trim().min(5).max(2000),
  location: z.string().max(500),
  scope: z.string().max(12000),
  terms: z.string().trim().max(12000),
  amount: z.string(),
  total_amount: z.string(),
  rate_unit: z.enum([
    "per_day",
    "per_hour",
    "per_teaching_unit",
    "fixed_total",
  ]),
  cancel: z.boolean(),
  sessions: z
    .array(
      z.object({
        starts_at: z.string().min(1),
        ends_at: z.string().min(1),
        sourceIndex: z.number().int().nonnegative().nullable(),
      }),
    )
    .min(1)
    .max(60),
});
// Customer forms deliberately contain no private terms or compensation. Their
// hidden defaults must not require invented terms merely to pass form validation.
const customerFormSchema = formSchema.extend({ terms: z.string().max(12000) });
/** Edit one captured draft snapshot. Polling does not replace reviewed fields;
 * zoned inputs become explicit instants before the server revalidates them. */
export function ChangeForm({
  candidates,
  original,
  initialClaim,
  initialCancel = false,
  rangeEditor = false,
  onSavingChange,
  onDone,
}: {
  candidates: ChangeCandidate[];
  original?: AssignmentChange;
  initialClaim?: string;
  initialCancel?: boolean;
  rangeEditor?: boolean;
  onSavingChange: (saving: boolean) => void;
  onDone: (id?: string) => void;
}) {
  const { t } = useTranslation("changes");
  const online = useOnline(),
    client = useQueryClient(),
    request = useRequest();
  const [openedAt] = useState(Date.now);
  const [invalidTime, setInvalidTime] = useState(false),
    [invalidMoney, setInvalidMoney] = useState(false);
  const [invalidLocation, setInvalidLocation] = useState(false);
  const [selected, setSelected] = useState(
    () =>
      original?.claim_id ??
      (initialClaim
        ? (candidates.find((item) => item.claim_id === initialClaim)
            ?.claim_id ?? "")
        : (candidates[0]?.claim_id ?? "")),
  );
  const candidate = candidates.find((item) => item.claim_id === selected);
  const unavailable =
    !original && !candidate && Boolean(initialClaim || selected);
  // Bind the form defaults and precise instants to the same reviewed selection.
  // Background refreshes may update eligibility without replacing draft values.
  const [source, setSource] = useState(
    () => original?.proposed ?? candidate?.current,
  );
  const locationHidden = Boolean(
    (original?.proposed ?? candidate?.current ?? source)?.location_hidden,
  );
  const linkedCourse = Boolean(source?.course_run_id);
  const scheduleEditable =
    !linkedCourse ||
    (original?.schedule_editable ?? candidate?.schedule_editable ?? false);
  const zone = source?.time_zone ?? "Europe/Berlin";
  const customerView =
    original?.customer_view ?? candidate?.customer_view ?? false;
  const sharedSchedule =
    original?.shared_schedule_only ?? candidate?.shared_schedule_only ?? false;
  const sessionCountEditable = !linkedCourse || sharedSchedule;
  const confirmedSessions = original?.original.sessions ?? source?.sessions;
  const startedSessions = new Set(
    sharedSchedule
      ? (source?.sessions ?? []).flatMap((session, index) =>
          Date.parse(session.starts_at) <= openedAt &&
          confirmedSessions?.some(
            (confirmed) =>
              confirmed.starts_at === session.starts_at &&
              confirmed.ends_at === session.ends_at,
          )
            ? [index]
            : [],
        )
      : [],
  );
  const sharedCommercial = Boolean(
    original?.shared_commercial_editable ??
    candidate?.shared_commercial_editable,
  );
  const commercialFields =
    !customerView && (!sharedSchedule || sharedCommercial);
  const canPrice =
    commercialFields && (original?.can_price ?? candidate?.can_price ?? false);
  const commissioned =
    original?.commissioned ?? candidate?.commissioned ?? false;
  const defaults = (s: AssignmentSnapshot | undefined) => ({
    claim: selected,
    reason: original?.reason ?? "",
    location: s?.location ?? "",
    scope: s?.scope ?? "",
    terms: s?.terms ?? "",
    amount: String(s?.amount ?? ""),
    total_amount: String(s?.total_amount ?? ""),
    rate_unit: s?.rate_unit ?? ("per_day" as const),
    cancel: original ? (s?.cancel ?? false) : initialCancel,
    sessions: (s?.sessions ?? []).map((session, sourceIndex) => ({
      sourceIndex,
      starts_at: DateTime.fromISO(session.starts_at)
        .setZone(s!.time_zone)
        .toFormat("yyyy-MM-dd'T'HH:mm"),
      ends_at: DateTime.fromISO(session.ends_at)
        .setZone(s!.time_zone)
        .toFormat("yyyy-MM-dd'T'HH:mm"),
    })),
  });
  const {
    register,
    control,
    handleSubmit,
    reset,
    formState: { errors },
  } = useForm<z.infer<typeof formSchema>>({
    resolver: zodResolver(commercialFields ? formSchema : customerFormSchema),
    defaultValues: defaults(source),
  });
  const sessions = useWatch({
    control,
    name: "sessions",
    disabled: !rangeEditor,
  });
  const { fields, append, remove, replace } = useFieldArray({
    control,
    name: "sessions",
  });
  const save = useMutation({
    onMutate: () => onSavingChange(true),
    onSettled: () => onSavingChange(false),
    mutationFn: async (values: z.infer<typeof formSchema>) => {
      setInvalidTime(false);
      setInvalidMoney(false);
      setInvalidLocation(false);
      if (
        !sharedSchedule &&
        !locationHidden &&
        source?.delivery_type === "online" &&
        values.location !== source.location
      ) {
        try {
          const url = new URL(values.location);
          if (url.protocol !== "https:" || url.username || url.password)
            throw new Error("invalid_location");
        } catch {
          setInvalidLocation(true);
          throw new Error("invalid_location");
        }
      }
      const changes: ChangeInput["changes"] = sharedSchedule
        ? {}
        : {
            scope: values.scope,
            ...(locationHidden ? {} : { location: values.location }),
          };
      // Unchanged inputs retain exact instants even if the local editor
      // displays whole minutes. The server rechecks linked-course eligibility.
      if (scheduleEditable && !values.cancel) {
        const initial = defaults(source).sessions;
        changes.sessions = values.sessions.map((item) => {
          // Fields retain their original row index even after another row is removed.
          // Only the captured snapshot supplies the exact saved instants.
          const index = item.sourceIndex;
          const existing = index === null ? undefined : source?.sessions[index];
          const originalInput = index === null ? undefined : initial[index];
          const start =
            existing && item.starts_at === originalInput?.starts_at
              ? existing.starts_at
              : zonedInstant(item.starts_at, zone);
          const end =
            existing && item.ends_at === originalInput?.ends_at
              ? existing.ends_at
              : zonedInstant(item.ends_at, zone);
          if (!start || !end || Date.parse(end) <= Date.parse(start)) {
            setInvalidTime(true);
            throw new Error("time");
          }
          return { starts_at: start, ends_at: end };
        });
      }
      if (commercialFields) changes.terms = values.terms;
      if (!customerView && !sharedSchedule) changes.cancel = values.cancel;
      if (canPrice) {
        const money = z.string().regex(/^\d{1,10}(?:[.,]\d{1,2})?$/);
        if (
          !money.safeParse(values.amount).success ||
          !money.safeParse(values.total_amount).success
        ) {
          setInvalidMoney(true);
          throw new Error("money");
        }
        changes.amount = Number(values.amount.replace(",", "."));
        changes.total_amount = Number(values.total_amount.replace(",", "."));
        if (!sharedSchedule) changes.rate_unit = values.rate_unit;
      }
      const payload = { reason: values.reason, changes };
      return saveAssignmentChange(
        original?.id ?? null,
        values.claim,
        payload,
        original?.version ?? 0,
        request({
          claim: values.claim,
          version: original?.version ?? 0,
          payload,
        }),
      );
    },
    onSuccess: async (id) => {
      await refreshAssignmentChanges(client);
      onDone(id);
    },
  });
  return (
    <form
      noValidate
      onSubmit={handleSubmit((values) => {
        if (online && !save.isPending && source && (candidate || original))
          save.mutate(values);
      })}
    >
      <p className="muted">{t("scopeHint")}</p>
      <Field
        id="change-assignment"
        label={t("assignment")}
        error={Boolean(errors.claim)}
      >
        <select
          id="change-assignment"
          {...register("claim")}
          aria-describedby={
            unavailable ? "change-assignment-unavailable" : undefined
          }
          disabled={Boolean(original) || save.isPending}
          onChange={(event) => {
            const id = event.target.value;
            setSelected(id);
            const chosen = candidates.find((item) => item.claim_id === id);
            const nextSource = chosen?.current;
            setSource(nextSource);
            reset({ ...defaults(nextSource), claim: id });
            setInvalidTime(false);
            setInvalidMoney(false);
            setInvalidLocation(false);
            save.reset();
          }}
        >
          {unavailable && (
            <option value={selected} disabled>
              {t("selectAssignment")}
            </option>
          )}
          {candidates.map((item) => (
            <option key={item.claim_id} value={item.claim_id}>
              {item.title} · {item.lecturer_name}
            </option>
          ))}
          {original && !candidate && (
            <option value={original.claim_id}>{original.original.title}</option>
          )}
        </select>
        {unavailable && (
          <p id="change-assignment-unavailable" className="muted">
            {t("assignmentUnavailable")}
          </p>
        )}
      </Field>
      <Field
        id="change-reason"
        label={t("reason")}
        error={Boolean(errors.reason)}
      >
        <textarea
          id="change-reason"
          rows={3}
          disabled={save.isPending}
          {...register("reason")}
        />
      </Field>
      {sharedSchedule ? (
        <p className="muted">
          {t(
            customerView ? "customerSharedScheduleHelp" : "sharedScheduleHelp",
          )}
        </p>
      ) : (
        <>
          {locationHidden ? (
            <p className="muted">{t("locationHidden")}</p>
          ) : (
            <Field
              id="change-location"
              label={t("location")}
              error={Boolean(errors.location) || invalidLocation}
            >
              <input
                id="change-location"
                disabled={save.isPending}
                {...register("location")}
              />
            </Field>
          )}
          <Field
            id="change-scope"
            label={t("scope")}
            error={Boolean(errors.scope)}
          >
            <textarea
              id="change-scope"
              rows={4}
              disabled={save.isPending}
              {...register("scope")}
            />
          </Field>
        </>
      )}
      {sharedCommercial && <p className="muted">{t("sharedCommercialHelp")}</p>}
      {commercialFields && (
        <Field
          id="change-terms"
          label={t("terms")}
          error={Boolean(errors.terms)}
        >
          <textarea
            id="change-terms"
            rows={4}
            disabled={save.isPending}
            {...register("terms")}
          />
        </Field>
      )}
      {customerView && !sharedSchedule && (
        <p className="muted">{t("customerScope")}</p>
      )}
      {commissioned && canPrice && <p className="muted">{t("commissioned")}</p>}
      {canPrice && (
        <fieldset className="changes-money" disabled={save.isPending}>
          <legend>
            {t("currency")}: {source?.currency}
          </legend>
          <Field id="change-amount" label={t("amount")} error={invalidMoney}>
            <input
              id="change-amount"
              inputMode="decimal"
              {...register("amount")}
            />
          </Field>
          <Field
            id="change-total"
            label={t("total_amount")}
            error={invalidMoney}
          >
            <input
              id="change-total"
              inputMode="decimal"
              {...register("total_amount")}
            />
          </Field>
          <Field id="change-unit" label={t("rate_unit")}>
            <select
              id="change-unit"
              aria-readonly={commissioned || sharedSchedule}
              {...register("rate_unit")}
            >
              {(
                [
                  "per_day",
                  "per_hour",
                  "per_teaching_unit",
                  "fixed_total",
                ] as const
              )
                .filter(
                  (unit) =>
                    (!commissioned && !sharedSchedule) ||
                    unit === source?.rate_unit,
                )
                .map((unit) => (
                  <option key={unit} value={unit}>
                    {t(unit)}
                  </option>
                ))}
            </select>
          </Field>
        </fieldset>
      )}
      {!scheduleEditable ? (
        <p className="muted">
          {t(sharedSchedule ? "sharedUnavailable" : "linkedSessions")}
        </p>
      ) : (
        <fieldset className="changes-sessions" disabled={save.isPending}>
          <legend>{t("sessions")}</legend>
          <p className="muted">{t("dateHint", { zone })}</p>
          {linkedCourse && (
            <p className="muted">
              {t(sharedSchedule ? "sharedSessionCount" : "linkedSessionCount")}
            </p>
          )}
          {startedSessions.size > 0 && (
            <p className="muted">{t("sharedStartedSessions")}</p>
          )}
          {rangeEditor && startedSessions.size === 0 && (
            <JobDateRange
              key={selected}
              prefix="change"
              sessions={sessions ?? []}
              requiredCount={
                sessionCountEditable ? undefined : source?.sessions.length
              }
              disabled={save.isPending || !online}
              onApply={(next) => {
                replace(
                  next.map((slot) => ({
                    ...slot,
                    sourceIndex:
                      sessions?.find(
                        (session) =>
                          session.starts_at === slot.starts_at &&
                          session.ends_at === slot.ends_at,
                      )?.sourceIndex ?? null,
                  })),
                );
              }}
            />
          )}
          {fields.map((item, index) => {
            const started =
              item.sourceIndex !== null &&
              startedSessions.has(item.sourceIndex);
            return (
              <div key={item.id} className="changes-session">
                <Field
                  id={`change-start-${index}`}
                  label={`${t("start")} ${index + 1}`}
                  error={
                    Boolean(errors.sessions?.[index]?.starts_at) || invalidTime
                  }
                >
                  <input
                    type="datetime-local"
                    readOnly={started}
                    {...register(`sessions.${index}.starts_at`)}
                  />
                </Field>
                <Field
                  id={`change-end-${index}`}
                  label={`${t("end")} ${index + 1}`}
                  error={
                    Boolean(errors.sessions?.[index]?.ends_at) || invalidTime
                  }
                >
                  <input
                    type="datetime-local"
                    readOnly={started}
                    {...register(`sessions.${index}.ends_at`)}
                  />
                </Field>
                {sessionCountEditable && (
                  <Button
                    type="button"
                    variant="ghost"
                    disabled={started || fields.length <= 1}
                    onClick={() => remove(index)}
                  >
                    {t("removeSession")}
                  </Button>
                )}
              </div>
            );
          })}
          {sessionCountEditable && (
            <Button
              type="button"
              variant="secondary"
              disabled={fields.length >= 60}
              onClick={() =>
                append({ starts_at: "", ends_at: "", sourceIndex: null })
              }
            >
              {t("addSession")}
            </Button>
          )}
        </fieldset>
      )}
      {!customerView && !sharedSchedule && (
        <label className="checkbox-label">
          <input
            type="checkbox"
            disabled={save.isPending}
            {...register("cancel")}
          />
          {t("cancelCourse")}
        </label>
      )}
      {!customerView && !sharedSchedule && (
        <p className="muted">{t("cancelHint")}</p>
      )}
      <div className="changes-controls">
        <Button
          disabled={
            !online || save.isPending || !source || (!candidate && !original)
          }
        >
          {t(save.isPending ? "savingDraft" : "save")}
        </Button>
        <Button
          type="button"
          variant="ghost"
          disabled={save.isPending}
          onClick={() => onDone()}
        >
          {t("cancel")}
        </Button>
      </div>
      {save.isError && <MutationError error={save.error} />}
    </form>
  );
}
/** Render authored comparison values as React text and format original currency
 * for display only; all financial calculations remain in PostgreSQL. */
function Value({
  snapshot,
  field,
}: {
  snapshot: AssignmentSnapshot;
  field:
    | "location"
    | "scope"
    | "terms"
    | "amount"
    | "total_amount"
    | "rate_unit"
    | "sessions"
    | "cancel";
}) {
  const { t, i18n } = useTranslation("changes");
  if (field === "sessions")
    return (
      <ol className="changes-session-summary">
        {snapshot.sessions.map((session, index) => (
          <li key={index}>
            {dateTime(session.starts_at, i18n.language, snapshot.time_zone)} —{" "}
            {dateTime(session.ends_at, i18n.language, snapshot.time_zone)}
          </li>
        ))}
      </ol>
    );
  if (field === "cancel")
    return <span>{snapshot.cancel ? t("yes") : "—"}</span>;
  if (field === "amount" || field === "total_amount")
    return (
      <span>
        {snapshot[field] === null || !snapshot.currency
          ? t("notVisible")
          : new Intl.NumberFormat(i18n.language, {
              style: "currency",
              currency: snapshot.currency,
            }).format(snapshot[field])}
      </span>
    );
  if (field === "rate_unit")
    return <span>{t(snapshot.rate_unit ?? "notVisible")}</span>;
  return <span className="changes-authored">{snapshot[field] || "—"}</span>;
}
/** Submit only the displayed immutable proposal/version. Consent is explicit,
 * and rejection/withdrawal require a reason before calling the server. */
function DetailActions({ change }: { change: AssignmentChange }) {
  const { t } = useTranslation("changes");
  const online = useOnline(),
    client = useQueryClient(),
    request = useRequest();
  const [note, setNote] = useState(""),
    [consent, setConsent] = useState(false);
  const mutation = useMutation({
    mutationFn: (action: AssignmentChangeAction) =>
      changeAssignmentAction(
        change.id,
        action,
        change.version,
        note,
        request({ action, version: change.version, note }),
      ),
    onSuccess: () => refreshAssignmentChanges(client),
  });
  const disabled = !online || mutation.isPending;
  const canAccept = change.can_respond && !change.awaits_location_disclosure;
  const canReject = change.can_respond || change.can_coordinate;
  return (
    <section className="panel changes-decisions">
      {change.awaiting_coordination && (
        <p className="muted" role="status">
          {t("awaitingCoordination")}
        </p>
      )}
      {change.shared_schedule && (
        <p className="muted" role="status">
          {t("sharedProgress", change.shared_schedule)}{" "}
          {t(`sharedState.${change.shared_schedule.state}`)}
        </p>
      )}
      <p>
        {t("managerApproval")}:{" "}
        <strong>{t(change.manager_approved ? "yes" : "no")}</strong> ·{" "}
        {t("lecturerApproval")}:{" "}
        <strong>{t(change.lecturer_approved ? "yes" : "no")}</strong>
      </p>
      {change.can_respond && change.awaits_location_disclosure && (
        <p className="muted" role="status">
          {t("locationConsentHidden")}
        </p>
      )}
      {(canAccept || change.can_coordinate) && (
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={consent}
            onChange={(event) => setConsent(event.target.checked)}
          />
          {t(change.can_coordinate ? "coordinateConsent" : "consent")}
        </label>
      )}
      {(canReject || change.can_withdraw) && (
        <Field id="change-decision-note" label={t("note")}>
          <textarea
            id="change-decision-note"
            rows={2}
            maxLength={2000}
            value={note}
            onChange={(event) => setNote(event.target.value)}
          />
        </Field>
      )}
      <div className="changes-controls">
        {change.can_submit && (
          <Button disabled={disabled} onClick={() => mutation.mutate("submit")}>
            {t(
              change.customer_view && change.shared_schedule_only
                ? "submitForCoordination"
                : "submit",
            )}
          </Button>
        )}
        {change.can_coordinate && (
          <Button
            disabled={disabled || !consent}
            onClick={() => mutation.mutate("coordinate")}
          >
            {t("coordinate")}
          </Button>
        )}
        {canAccept && (
          <Button
            disabled={disabled || !consent}
            onClick={() => mutation.mutate("accept")}
          >
            {t("accept")}
          </Button>
        )}
        {canReject && (
          <Button
            variant="danger"
            disabled={disabled || note.trim().length < 5}
            onClick={() => mutation.mutate("reject")}
          >
            {t("reject")}
          </Button>
        )}
        {change.can_withdraw && (
          <Button
            variant="ghost"
            disabled={disabled || note.trim().length < 5}
            onClick={() => mutation.mutate("withdraw")}
          >
            {t("withdraw")}
          </Button>
        )}
        {change.can_apply && (
          <Button disabled={disabled} onClick={() => mutation.mutate("apply")}>
            {t("apply")}
          </Button>
        )}
      </div>
      {mutation.isError && <MutationError error={mutation.error} />}{" "}
      {mutation.isSuccess && <Notice>{t("saved")}</Notice>}
      <p className="muted">{t("amendmentHint")}</p>
    </section>
  );
}
const finishedChanges = new Set(["rejected", "withdrawn", "applied"]);

/** Route owner for scoped list/detail and modal drafts. Any failed permission
 * refresh hides retained records; query state remains actor-scoped and online. */
export function ChangeRequestsPage() {
  const { t, i18n } = useTranslation("changes"),
    { session } = useAuth(),
    { id } = useParams<{ id: string }>(),
    [params, setParams] = useSearchParams(),
    navigate = useNavigate(),
    online = useOnline();
  const actor = session!.user.id;
  const history = params.get("view") === "history";
  const changes = useQuery(changesQuery(actor, id));
  const candidates = useQuery({
    ...changeCandidatesQuery(actor),
    enabled: !history || Boolean(id),
  });
  const roles = useQuery({
    ...userRolesQuery(actor),
    enabled: !id && !history,
  });
  const permissions = useQuery({
    ...permissionsQuery(actor),
    enabled: !id && !history,
  });
  const [edit, setEdit] = useState<AssignmentChange | null | undefined>();
  const [savingDraft, setSavingDraft] = useState(false);
  const [startingCancellation, setStartingCancellation] = useState(false);
  if (changes.isError || (candidates.isEnabled && candidates.isError))
    return (
      <ErrorState
        retry={() => {
          void changes.refetch();
          if (candidates.isEnabled) void candidates.refetch();
        }}
      />
    );
  if (changes.isPending || (candidates.isEnabled && candidates.isPending))
    return <Loading />;
  const selected = id ? changes.data[0] : undefined;
  if (id && !selected) return <ErrorState />;
  const options = candidates.data ?? [];
  const cancellable = options.filter(
    (item) => !item.customer_view && !item.shared_schedule_only,
  );
  const lecturerNames = new Map(
    options.map((candidate) => [candidate.claim_id, candidate.lecturer_name]),
  );
  const selectedLecturer = selected && lecturerNames.get(selected.claim_id);
  const visibleChanges = changes.data.filter(
    (change) => finishedChanges.has(change.status) === history,
  );
  function selectView(showHistory: boolean) {
    setParams(showHistory ? { view: "history" } : {});
  }
  const initialClaim = params.get("claim") ?? undefined;
  const requestedDraft =
    !id && params.get("new") === "1" && Boolean(initialClaim);
  const matchingCandidate = options.some(
    (candidate) => candidate.claim_id === initialClaim,
  );
  const draftOpen = edit !== undefined || (requestedDraft && matchingCandidate);
  function closeDraft() {
    setEdit(undefined);
    setStartingCancellation(false);
    if (params.has("new")) {
      const next = new URLSearchParams(params);
      next.delete("new");
      setParams(next, { replace: true });
    }
  }
  return (
    <>
      <PageHeading
        title={selected?.original.title ?? t("title")}
        description={t(selected ? "intro" : "deskIntro")}
        action={
          <div className="changes-controls">
            <Button
              variant="secondary"
              disabled={!online || changes.isFetching}
              onClick={() => {
                void changes.refetch();
                if (candidates.isEnabled) void candidates.refetch();
              }}
            >
              <RefreshCw size={17} aria-hidden="true" />
              {t("refresh")}
            </Button>
            {!id && !history && (
              <Button
                disabled={!online || !options.length}
                onClick={() => {
                  setStartingCancellation(false);
                  setEdit(null);
                }}
              >
                <Plus size={17} aria-hidden="true" />
                {t("new")}
              </Button>
            )}
          </div>
        }
      />
      {selected && <p className="muted">{t("scopeHint")}</p>}
      <div className="page-actions">
        {selected ? (
          <Button asChild variant="ghost">
            <Link
              to={
                finishedChanges.has(selected.status)
                  ? "/changes?view=history"
                  : "/changes"
              }
            >
              <ArrowLeft size={16} aria-hidden="true" />
              {t("overview")}
            </Link>
          </Button>
        ) : (
          <div
            className="changes-controls"
            role="group"
            aria-label={t("caseViews")}
          >
            <Button
              type="button"
              variant={history ? "ghost" : "default"}
              aria-pressed={!history}
              onClick={() => selectView(false)}
            >
              {t("openCases")}
            </Button>
            <Button
              type="button"
              variant={history ? "default" : "ghost"}
              aria-pressed={history}
              onClick={() => selectView(true)}
            >
              {t("caseHistory")}
            </Button>
          </div>
        )}
        <Button asChild variant="secondary">
          <Link to="/delivery">{t("deliveryEvidence")}</Link>
        </Button>
      </div>
      {!online && <Notice kind="error">{t("offline")}</Notice>}
      {requestedDraft && !matchingCandidate && !draftOpen && (
        <Notice kind="error">{t("assignmentUnavailable")}</Notice>
      )}
      {selected ? (
        <div className="section-stack">
          <section className="panel changes-summary">
            <span className={`badge changes-status-${selected.status}`}>
              {t(
                selected.awaiting_coordination
                  ? "coordinationStatus"
                  : selected.status,
              )}
            </span>
            {selected.shared_schedule_only && selectedLecturer && (
              <p className="muted">
                {t("sharedLecturer", { name: selectedLecturer })}
              </p>
            )}
            <p className="changes-authored">{selected.reason}</p>
            <div className="changes-controls">
              <Button asChild variant="ghost">
                <Link to={`/jobs/${selected.original.job_id}`}>
                  {t("source")}
                </Link>
              </Button>
              {selected.can_edit && (
                <Button
                  variant="secondary"
                  disabled={!online}
                  onClick={() => setEdit(selected)}
                >
                  {t("edit")}
                </Button>
              )}
            </div>
          </section>
          <section className="panel">
            <h2 id="change-comparison-title">{t("comparison")}</h2>
            <div
              className="changes-comparison"
              role="region"
              aria-labelledby="change-comparison-title"
              tabIndex={0}
            >
              <table>
                <thead>
                  <tr>
                    <th scope="col">{t("field")}</th>
                    <th scope="col">{t("original")}</th>
                    <th scope="col">{t("proposed")}</th>
                  </tr>
                </thead>
                <tbody>
                  {(
                    [
                      "sessions",
                      "location",
                      "scope",
                      "terms",
                      "amount",
                      "total_amount",
                      "rate_unit",
                      "cancel",
                    ] as const
                  )
                    .filter((field) =>
                      selected.shared_schedule_only
                        ? field === "sessions" ||
                          (!selected.customer_view &&
                            (field === "terms" ||
                              field === "amount" ||
                              field === "total_amount") &&
                            selected.original[field] !==
                              selected.proposed[field])
                        : !selected.customer_view ||
                          ["sessions", "location", "scope"].includes(field),
                    )
                    .filter(
                      (field) =>
                        field !== "location" ||
                        !selected.original.location_hidden,
                    )
                    .map((field) => (
                      <tr key={field}>
                        <th scope="row">
                          {t(field === "cancel" ? "cancelCourse" : field)}
                        </th>
                        <td>
                          <Value snapshot={selected.original} field={field} />
                        </td>
                        <td>
                          <Value snapshot={selected.proposed} field={field} />
                        </td>
                      </tr>
                    ))}
                </tbody>
              </table>
            </div>
          </section>
          <DetailActions
            key={`${selected.id}:${selected.version}`}
            change={selected}
          />
          <section className="panel changes-history">
            <h2>{t("history")}</h2>
            <ol>
              {selected.events.map((event, index) => (
                <li key={index}>
                  <strong>{t(`action_${event.action}`)}</strong> ·{" "}
                  {event.actor_name}
                  <small>
                    {dateTime(
                      event.created_at,
                      i18n.language,
                      selected.original.time_zone,
                    )}
                  </small>
                  {event.note && (
                    <p className="changes-authored">{event.note}</p>
                  )}
                </li>
              ))}
            </ol>
          </section>
        </div>
      ) : (
        <>
          {!history && (
            <AssignmentCaseActions
              actor={actor}
              canTeach={roles.isSuccess && hasTeachingRole(roles.data)}
              canManage={
                permissions.isSuccess &&
                permissions.data.includes("jobs.manage")
              }
              candidates={options}
              startCancellation={
                online && cancellable.length
                  ? () => {
                      setStartingCancellation(true);
                      setEdit(null);
                    }
                  : undefined
              }
            />
          )}
          {visibleChanges.length > 0 && (
            <div className="changes-cards">
              {visibleChanges.map((change) => (
                <article className="panel" key={change.id}>
                  <div className="section-heading">
                    <GitCompareArrows className="blue" aria-hidden="true" />
                    {change.proposed.cancel && (
                      <small>{t("cancellationType")}</small>
                    )}
                    <span className={`badge changes-status-${change.status}`}>
                      {t(
                        change.awaiting_coordination
                          ? "coordinationStatus"
                          : change.status,
                      )}
                    </span>
                  </div>
                  <h2>
                    <Link to={`/changes/${change.id}`}>
                      {change.original.title}
                    </Link>
                  </h2>
                  {change.shared_schedule_only &&
                    lecturerNames.get(change.claim_id) && (
                      <p className="muted">
                        {t("sharedLecturer", {
                          name: lecturerNames.get(change.claim_id),
                        })}
                      </p>
                    )}
                  {change.shared_schedule && (
                    <p className="muted">
                      {t("sharedProgress", change.shared_schedule)}
                    </p>
                  )}
                  <p className="changes-authored">{change.reason}</p>
                  <div className="changes-controls">
                    <TextLink to={`/changes/${change.id}`}>
                      {t("open")}
                    </TextLink>
                    <TextLink to={`/jobs/${change.original.job_id}`}>
                      {t("source")}
                    </TextLink>
                  </div>
                </article>
              ))}
            </div>
          )}
          {!visibleChanges.length && (
            <section className="panel">
              <p>{t(history ? "noPastAmendments" : "empty")}</p>
              {!history && !options.length && (
                <p className="muted">{t("noAssignments")}</p>
              )}
            </section>
          )}
          <AssignmentCaseLog
            actor={actor}
            history={history}
            changes={changes.data}
          />
        </>
      )}
      <Dialog
        open={draftOpen}
        closeDisabled={savingDraft}
        onOpenChange={(open) => {
          if (!open) closeDraft();
        }}
        title={t(
          edit ? "edit" : startingCancellation ? "startCancellation" : "new",
        )}
        description={t("intro")}
      >
        {draftOpen && (
          <ChangeForm
            candidates={startingCancellation ? cancellable : options}
            original={edit ?? undefined}
            initialClaim={initialClaim}
            initialCancel={startingCancellation}
            onSavingChange={setSavingDraft}
            onDone={(change) => {
              if (change) {
                setEdit(undefined);
                setStartingCancellation(false);
                void navigate(`/changes/${change}`);
              } else closeDraft();
            }}
          />
        )}
      </Dialog>
    </>
  );
}
/** Existing job details call this with an authorised claim identifier. It links
 * to the same persisted amendments rather than creating a second workflow. */
export function AssignmentAmendments({
  actor,
  claimId,
}: {
  actor: string;
  claimId: string;
}) {
  const { t } = useTranslation("changes");
  const changes = useQuery(changesQuery(actor));
  if (changes.isError)
    return <ErrorState retry={() => void changes.refetch()} />;
  if (changes.isPending) return <Loading />;
  const relevant = changes.data.filter((change) => change.claim_id === claimId);
  return (
    <section className="panel changes-linked">
      <h2>{t("title")}</h2>
      {relevant.map((change) => (
        <p key={change.id}>
          <Link to={`/changes/${change.id}`}>
            {t(
              change.awaiting_coordination
                ? "coordinationStatus"
                : change.status,
            )}{" "}
            · {change.reason}
          </Link>
        </p>
      ))}
      <TextLink to={`/changes?claim=${claimId}&new=1`}>{t("new")}</TextLink>
    </section>
  );
}
