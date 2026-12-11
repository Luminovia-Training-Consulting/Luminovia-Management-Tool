/** Authenticated before/after review, explicit two-party consent and draft
 * authoring for the existing job workflow. Server snapshots own permissions and
 * transitions; this screen never confirms or applies a local optimistic change. */
import { useState } from "react";
import {
  Link,
  useLocation,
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
import { scheduledRateQuote } from "../commercial/scheduled-rate";
import { templateTeachingUnitMinutes } from "../operations/course-building-block-schema";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import { portalInternalEdition } from "../../lib/installation-brand";
import { hasTeachingRole } from "../auth/internal-capabilities";
import { permissionsQuery, userRolesQuery } from "../../lib/queries";
import { AssignmentCaseActions, AssignmentCaseLog } from "./assignment-cases";
import { CasePageNavigation } from "./case-page-navigation";
import { useCasePageNavigation } from "./use-case-page-navigation";
import { dateTime, dateTimeRange, money, zonedInstant } from "../../lib/dates";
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
  changeCasePageQuery,
  changeDetailQuery,
  refreshAssignmentChanges,
  saveAssignmentChange,
  type AssignmentChange,
  type AssignmentSnapshot,
  type ChangeCandidate,
  type ChangeInput,
} from "./api";
import type { AssignmentChangeAction } from "./schema";
import { useRequest } from "./use-request";
import {
  CompanyAssignmentChangeLauncher,
  CompanyAssignmentChangeReview,
  CompanyAssignmentPriceValue,
} from "./company-assignment-change";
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
const decimalAmount = z.string().regex(/^\d{1,10}(?:[.,]\d{1,2})?$/);
function chargeAmount(text: string | undefined) {
  return text && decimalAmount.safeParse(text).success
    ? Number(text.replace(",", "."))
    : null;
}

function AgreementFeePreview({
  snapshot,
  proposedTotal,
  proposedRate,
}: {
  snapshot: AssignmentSnapshot;
  proposedTotal: number | null;
  proposedRate?: number | null;
}) {
  const { t, i18n } = useTranslation("changes");
  const { currency } = snapshot;
  if (!currency || snapshot.total_amount === null) return null;
  const displayMoney = (value: number) => money(value, currency, i18n.language);
  return (
    <div aria-live="polite">
      <dl>
        {snapshot.amount !== null && snapshot.rate_unit && (
          <>
            <dt>{t("retirementCurrentRate")}</dt>
            <dd>
              {displayMoney(snapshot.amount)} · {t(snapshot.rate_unit)}
            </dd>
          </>
        )}
        <dt>{t("retirementCurrentTotal")}</dt>
        <dd>{displayMoney(snapshot.total_amount)}</dd>
        {proposedRate != null && snapshot.rate_unit !== "fixed_total" && (
          <>
            <dt>{t("feeCorrectedRate")}</dt>
            <dd>{displayMoney(proposedRate)}</dd>
          </>
        )}
        {proposedTotal !== null && (
          <>
            <dt>{t("retirementProposedTotal")}</dt>
            <dd>{displayMoney(proposedTotal)}</dd>
          </>
        )}
      </dl>
      <p className="muted">{t("retirementAgreement")}</p>
    </div>
  );
}
/** Edit one captured draft snapshot. Polling does not replace reviewed fields;
 * zoned inputs become explicit instants before the server revalidates them. */
function ChangeForm({
  candidates,
  original,
  initialClaim,
  initialCorrection,
  initialCancel = false,
  canManageSchedule,
  onSavingChange,
  onDone,
}: {
  candidates: ChangeCandidate[];
  original?: AssignmentChange;
  initialClaim?: string;
  initialCorrection?: "schedule" | "fee";
  initialCancel?: boolean;
  canManageSchedule: boolean;
  onSavingChange: (saving: boolean) => void;
  onDone: (id?: string) => void;
}) {
  const { t, i18n } = useTranslation("changes");
  const online = useOnline(),
    client = useQueryClient(),
    request = useRequest();
  const [openedAt] = useState(Date.now);
  const [invalidTime, setInvalidTime] = useState(false),
    [invalidMoney, setInvalidMoney] = useState(false);
  const [invalidLocation, setInvalidLocation] = useState(false);
  const [changeMode, setChangeMode] = useState(
    original?.retire_session_id
      ? "retire"
      : original?.direct_fee_correction
        ? "fee"
        : original?.direct_schedule_correction
          ? "schedule"
          : (initialCorrection ?? "general"),
  );
  const retirementMode = changeMode === "retire";
  const feeMode = changeMode === "fee";
  const scheduleCorrectionMode = changeMode === "schedule";
  const directMode = feeMode || scheduleCorrectionMode;
  const [retirementSession, setRetirementSession] = useState(
    original?.retire_session_id ?? "",
  );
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
  const zone = source?.time_zone ?? "Europe/Berlin";
  const customerView =
    original?.customer_view ?? candidate?.customer_view ?? false;
  const retirementChoices = original
    ? original.retirement_candidates
    : candidate?.retirement_candidates;
  const chooseMode =
    !original && !initialCancel && !customerView && canManageSchedule;
  const chooseRetirement = chooseMode && Boolean(retirementChoices);
  const mayCorrectFee = Boolean(
    !customerView &&
    (original
      ? original.can_edit && original.can_direct_fee_correct
      : chooseMode && candidate?.can_direct_fee_correct),
  );
  const mayCorrectSchedule = Boolean(
    !customerView &&
    (original
      ? original.can_edit && original.can_direct_schedule_correct
      : chooseMode && candidate?.can_direct_schedule_correct),
  );
  const agreement = original?.original ?? candidate?.current ?? source;
  const retirements =
    !customerView && (chooseRetirement || original?.can_edit)
      ? (retirementChoices ?? [])
      : [];
  const retirement = retirements.find(
    ({ session_id }) => session_id === retirementSession,
  );
  const scheduleEditable = scheduleCorrectionMode
    ? mayCorrectSchedule
    : (Boolean(original) ||
        customerView ||
        (linkedCourse && canManageSchedule)) &&
      (!linkedCourse ||
        (original?.schedule_editable ?? candidate?.schedule_editable ?? false));
  const sharedSchedule =
    original?.shared_schedule_only ?? candidate?.shared_schedule_only ?? false;
  const sessionCountEditable =
    !scheduleCorrectionMode && (!linkedCourse || sharedSchedule);
  const confirmedSessions = original?.original.sessions ?? source?.sessions;
  const startedSessions = new Set(
    sharedSchedule || scheduleCorrectionMode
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
  const sharedCommercial = original?.shared_commercial_editable ?? false;
  const commercialFields =
    Boolean(original) &&
    !scheduleCorrectionMode &&
    !customerView &&
    (!sharedSchedule || sharedCommercial);
  const canPrice = commercialFields && (original?.can_price ?? false);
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
    setValue,
    formState: { errors },
  } = useForm<z.infer<typeof formSchema>>({
    resolver: zodResolver(commercialFields ? formSchema : customerFormSchema),
    defaultValues: defaults(source),
  });
  const { fields, append, remove } = useFieldArray({
    control,
    name: "sessions",
  });
  const [feeRateInput, feeTotalInput, feeUnit] = useWatch({
    control,
    name: ["amount", "total_amount", "rate_unit"],
  });
  const fixedFee = feeUnit === "fixed_total";
  const proposedFeeRate = chargeAmount(fixedFee ? feeTotalInput : feeRateInput);
  const proposedFeeTotal = chargeAmount(feeTotalInput);
  const scheduledFee =
    !fixedFee && agreement && proposedFeeRate !== null
      ? scheduledRateQuote(
          proposedFeeRate,
          feeUnit,
          agreement.sessions,
          agreement.time_zone,
          templateTeachingUnitMinutes,
        )
      : null;
  const save = useMutation({
    onMutate: () => onSavingChange(true),
    onSettled: () => onSavingChange(false),
    mutationFn: async (values: z.infer<typeof formSchema>) => {
      setInvalidTime(false);
      setInvalidMoney(false);
      setInvalidLocation(false);
      function saveDraft(changes: ChangeInput["changes"]) {
        const payload = { reason: values.reason, changes };
        const version = original?.version ?? 0;
        return saveAssignmentChange(
          original?.id ?? null,
          values.claim,
          payload,
          version,
          request({ claim: values.claim, version, payload }),
        );
      }
      if (retirementMode) {
        if (!retirement) throw new Error("retirement_unavailable");
        return saveDraft({ retire_session_id: retirement.session_id });
      }
      if (feeMode) {
        const total = chargeAmount(values.total_amount);
        const rate = fixedFee ? total : chargeAmount(values.amount);
        if (!mayCorrectFee || rate === null || total === null) {
          setInvalidMoney(true);
          throw new Error("fee_correction_unavailable");
        }
        return saveDraft({
          direct_fee_correction: true,
          amount: rate,
          total_amount: total,
          ...(values.rate_unit !== agreement?.rate_unit
            ? { rate_unit: values.rate_unit }
            : {}),
        });
      }
      if (
        !sharedSchedule &&
        !scheduleCorrectionMode &&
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
      // Cancellation belongs to the general proposal and is hidden in correction mode.
      if (scheduleEditable && (scheduleCorrectionMode || !values.cancel)) {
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
      if (scheduleCorrectionMode) {
        if (!mayCorrectSchedule || !changes.sessions)
          throw new Error("schedule_correction_unavailable");
        return saveDraft({
          direct_schedule_correction: true,
          sessions: changes.sessions,
        });
      }
      if (commercialFields) changes.terms = values.terms;
      if (!customerView && !sharedSchedule) changes.cancel = values.cancel;
      if (canPrice) {
        const rate = chargeAmount(values.amount);
        const total = chargeAmount(values.total_amount);
        if (rate === null || total === null) {
          setInvalidMoney(true);
          throw new Error("money");
        }
        changes.amount = rate;
        changes.total_amount = total;
        if (!sharedSchedule) changes.rate_unit = values.rate_unit;
      }
      return saveDraft(changes);
    },
    onSuccess: (id) => {
      void refreshAssignmentChanges(client);
      onDone(id);
    },
  });
  const canSave = Boolean(
    online &&
    !save.isPending &&
    source &&
    (candidate || original) &&
    (!retirementMode || retirement) &&
    (!feeMode || mayCorrectFee) &&
    (!scheduleCorrectionMode || mayCorrectSchedule),
  );
  return (
    <form
      className="changes-editor"
      noValidate
      onSubmit={handleSubmit((values) => {
        if (canSave) save.mutate(values);
      })}
    >
      {changeMode === "general" && !initialCancel && (
        <p className="muted changes-editor-intro">{t("scopeHint")}</p>
      )}
      <div className="changes-editor-selection">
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
              setChangeMode("general");
              setRetirementSession("");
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
              <option value={original.claim_id}>
                {original.original.title}
              </option>
            )}
          </select>
          {unavailable && (
            <p id="change-assignment-unavailable" className="muted">
              {t("assignmentUnavailable")}
            </p>
          )}
        </Field>
        {(chooseRetirement ||
          (chooseMode && (mayCorrectFee || mayCorrectSchedule))) && (
          <Field id="change-type" label={t("changeType")}>
            <select
              id="change-type"
              value={changeMode}
              disabled={save.isPending}
              onChange={(event) => {
                setChangeMode(event.currentTarget.value);
                setRetirementSession("");
                save.reset();
              }}
            >
              <option value="general">{t("generalChange")}</option>
              {chooseRetirement && (
                <option value="retire" disabled={!retirements.length}>
                  {t("retirement")}
                </option>
              )}
              {mayCorrectFee && (
                <option value="fee">{t("feeCorrection")}</option>
              )}
              {mayCorrectSchedule && (
                <option value="schedule">{t("scheduleCorrection")}</option>
              )}
            </select>
            {chooseRetirement && !retirements.length && (
              <p className="muted">{t("retirementUnavailable")}</p>
            )}
          </Field>
        )}
      </div>
      <Field
        id="change-reason"
        label={t("reason")}
        error={errors.reason && t("reasonLength")}
      >
        <textarea
          id="change-reason"
          rows={3}
          maxLength={2000}
          disabled={save.isPending}
          {...register("reason")}
        />
      </Field>
      {retirementMode ? (
        <fieldset
          className="changes-sessions"
          disabled={save.isPending || !online}
        >
          <legend>{t("retirement")}</legend>
          <Field id="change-retirement-session" label={t("retirementSession")}>
            <select
              id="change-retirement-session"
              value={retirementSession}
              disabled={!retirements.length}
              onChange={(event) => {
                setRetirementSession(event.currentTarget.value);
                save.reset();
              }}
            >
              <option value="" disabled>
                {t("retirementSelect")}
              </option>
              {!retirement &&
                original?.retired_session?.session_id === retirementSession && (
                  <option value={retirementSession} disabled>
                    {dateTimeRange(
                      original.retired_session.starts_at,
                      original.retired_session.ends_at,
                      i18n.language,
                      zone,
                    )}
                  </option>
                )}
              {retirements.map((session) => (
                <option key={session.session_id} value={session.session_id}>
                  {dateTimeRange(
                    session.starts_at,
                    session.ends_at,
                    i18n.language,
                    zone,
                  )}
                </option>
              ))}
            </select>
          </Field>
          {!retirements.length && (
            <p className="muted">{t("retirementUnavailable")}</p>
          )}
          {retirement && agreement && (
            <AgreementFeePreview
              snapshot={agreement}
              proposedTotal={retirement.proposed_total_amount}
            />
          )}
        </fieldset>
      ) : feeMode ? (
        <fieldset
          className="changes-money"
          disabled={save.isPending || !online || !mayCorrectFee}
        >
          <legend>{t("feeCorrection")}</legend>
          <Field id="change-corrected-unit" label={t("rate_unit")}>
            <select id="change-corrected-unit" {...register("rate_unit")}>
              <option value="fixed_total">{t("fixed_total")}</option>
              <option value="per_teaching_unit">
                {t("per_teaching_unit")}
              </option>
              <option value="per_hour">{t("per_hour")}</option>
              <option value="per_day">{t("per_day")}</option>
            </select>
          </Field>
          {!fixedFee && (
            <Field
              id="change-corrected-rate"
              label={t("feeCorrectedRate")}
              error={invalidMoney}
            >
              <input
                id="change-corrected-rate"
                inputMode="decimal"
                {...register("amount")}
              />
            </Field>
          )}
          <Field
            id="change-corrected-total"
            label={t("feeCorrectedTotal")}
            error={invalidMoney}
          >
            <input
              id="change-corrected-total"
              inputMode="decimal"
              {...register("total_amount")}
            />
          </Field>
          {!fixedFee && (
            <Button
              type="button"
              variant="secondary"
              disabled={!scheduledFee}
              onClick={() =>
                scheduledFee &&
                setValue("total_amount", String(scheduledFee.total), {
                  shouldDirty: true,
                })
              }
            >
              {t("feeCalculateTotal")}
            </Button>
          )}
          {agreement && (
            <AgreementFeePreview
              snapshot={agreement}
              proposedRate={proposedFeeRate}
              proposedTotal={proposedFeeTotal}
            />
          )}
        </fieldset>
      ) : (
        <>
          {scheduleCorrectionMode ? null : sharedSchedule ? (
            <p className="muted">
              {t(
                customerView
                  ? "customerSharedScheduleHelp"
                  : "sharedScheduleHelp",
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
                  className="changes-editor-scope"
                  id="change-scope"
                  rows={6}
                  disabled={save.isPending}
                  {...register("scope")}
                />
              </Field>
            </>
          )}
          {!scheduleCorrectionMode && sharedCommercial && (
            <p className="muted">{t("sharedCommercialHelp")}</p>
          )}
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
          {commissioned && canPrice && (
            <p className="muted">{t("commissioned")}</p>
          )}
          {canPrice && (
            <fieldset className="changes-money" disabled={save.isPending}>
              <legend>
                {t("currency")}: {source?.currency}
              </legend>
              <Field
                id="change-amount"
                label={t("amount")}
                error={invalidMoney}
              >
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
              {t(sharedSchedule ? "sharedUnavailable" : "fixedSchedule")}
            </p>
          ) : (
            <fieldset className="changes-sessions" disabled={save.isPending}>
              <legend>
                {t(scheduleCorrectionMode ? "scheduleCorrection" : "sessions")}
              </legend>
              <p className="muted">{t("dateHint", { zone })}</p>
              {scheduleCorrectionMode && (
                <p className="muted">{t("correctionSessionCount")}</p>
              )}
              {linkedCourse && !scheduleCorrectionMode && (
                <p className="muted">
                  {t(
                    sharedSchedule
                      ? "sharedSessionCount"
                      : "linkedSessionCount",
                  )}
                </p>
              )}
              {startedSessions.size > 0 && (
                <p className="muted">{t("sharedStartedSessions")}</p>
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
                        Boolean(errors.sessions?.[index]?.starts_at) ||
                        invalidTime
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
                        Boolean(errors.sessions?.[index]?.ends_at) ||
                        invalidTime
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
          {!customerView && !sharedSchedule && !scheduleCorrectionMode && (
            <label className="checkbox-label">
              <input
                type="checkbox"
                disabled={save.isPending}
                {...register("cancel")}
              />
              {t("cancelCourse")}
            </label>
          )}
          {!customerView && !sharedSchedule && !scheduleCorrectionMode && (
            <p className="muted">{t("cancelHint")}</p>
          )}
        </>
      )}
      {save.isError && <MutationError error={save.error} />}
      <div className="changes-controls changes-editor-actions">
        <Button disabled={!canSave}>
          {t(
            save.isPending
              ? "savingDraft"
              : directMode
                ? "reviewCorrection"
                : "save",
          )}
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
    | "title"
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
  const directOnly = Boolean(
    change.direct_fee_correction || change.direct_schedule_correction,
  );
  const [correctionReason, setCorrectionReason] = useState(
    directOnly ? change.reason : "",
  );
  const [correctionReviewed, setCorrectionReviewed] = useState(false);
  const mutation = useMutation({
    mutationFn: (action: AssignmentChangeAction) => {
      const actionNote =
        action === "apply_direct_correction" ? correctionReason.trim() : note;
      return changeAssignmentAction(
        change.id,
        action,
        change.version,
        actionNote,
        request({ action, version: change.version, note: actionNote }),
      );
    },
    onSuccess: () => refreshAssignmentChanges(client),
  });
  const disabled = !online || mutation.isPending;
  const canAccept = change.can_respond && !change.awaits_location_disclosure;
  const canReject = change.can_respond || change.can_coordinate;
  const canSubmit = change.can_submit && !directOnly;
  const submitRetirement = canSubmit && Boolean(change.retire_session_id);
  const canCorrect =
    Boolean(change.can_apply_direct_correction) &&
    !change.customer_view &&
    !change.requested_by_customer;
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
      {change.applied_as_correction ? (
        <p>{t("appliedAsCorrection")}</p>
      ) : directOnly ? null : (
        <p>
          {t("managerApproval")}:{" "}
          <strong>{t(change.manager_approved ? "yes" : "no")}</strong> ·{" "}
          {t("lecturerApproval")}:{" "}
          <strong>{t(change.lecturer_approved ? "yes" : "no")}</strong>
        </p>
      )}
      {change.can_respond && change.awaits_location_disclosure && (
        <p className="muted" role="status">
          {t("locationConsentHidden")}
        </p>
      )}
      {(canAccept || change.can_coordinate || submitRetirement) && (
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={consent}
            onChange={(event) => setConsent(event.target.checked)}
          />
          {t(
            change.can_coordinate
              ? "coordinateConsent"
              : submitRetirement
                ? "retirementManagerConsent"
                : "consent",
          )}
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
        {canSubmit && (
          <Button
            disabled={disabled || (submitRetirement && !consent)}
            onClick={() => mutation.mutate("submit")}
          >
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
      {canCorrect && (
        <details open={directOnly || undefined}>
          <summary>{t("directCorrection")}</summary>
          <Field
            id="direct-correction-reason"
            label={t("directCorrectionReason")}
          >
            <textarea
              id="direct-correction-reason"
              rows={2}
              maxLength={2000}
              disabled={disabled}
              value={correctionReason}
              onChange={(event) =>
                setCorrectionReason(event.currentTarget.value)
              }
            />
          </Field>
          <label className="checkbox-label">
            <input
              type="checkbox"
              disabled={disabled}
              checked={correctionReviewed}
              onChange={(event) =>
                setCorrectionReviewed(event.currentTarget.checked)
              }
            />
            {t("directCorrectionConfirm")}
          </label>
          <Button
            disabled={
              disabled ||
              !correctionReviewed ||
              correctionReason.trim().length < 5
            }
            onClick={() => mutation.mutate("apply_direct_correction")}
          >
            {t("directCorrectionApply")}
          </Button>
        </details>
      )}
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
  const lmsAvailability = useInternalLmsAvailability();
  const lmsAvailable = !portalInternalEdition || lmsAvailability === true;
  const companyText = useTranslation("companyAssignmentChanges").t;
  const actor = session!.user.id;
  const { key: locationKey } = useLocation();
  const history = params.get("view") === "history";
  const initialClaim = params.get("claim") ?? undefined;
  const initialJob = params.get("job");
  const requestedDraft =
    !id && params.get("new") === "1" && Boolean(initialClaim || initialJob);
  const [edit, setEdit] = useState<AssignmentChange | null | undefined>();
  const [savingDraft, setSavingDraft] = useState(false);
  const [startingCancellation, setStartingCancellation] = useState(false);
  const [needCaseCandidates, setNeedCaseCandidates] = useState(false);
  const [companyDraftLocation, setCompanyDraftLocation] = useState<string>();
  if (
    companyDraftLocation !== undefined &&
    companyDraftLocation !== locationKey
  )
    setCompanyDraftLocation(undefined);
  const navigation = useCasePageNavigation(`${actor}:${history}`);
  const detail = useQuery(changeDetailQuery(actor, id));
  const desk = useQuery({
    ...changeCasePageQuery(actor, { history, cursor: navigation.cursor }),
    enabled: !id,
  });
  const changes = id ? detail : desk;
  const roles = useQuery({
    ...userRolesQuery(actor),
    enabled: !id && !history,
  });
  const permissions = useQuery({
    ...permissionsQuery(actor),
    enabled: !id && !history,
  });
  const canManage =
    permissions.isSuccess && permissions.data.includes("jobs.manage");
  const canTeach = roles.isSuccess && hasTeachingRole(roles.data);
  const hasCompanyRole = roles.isSuccess && roles.data.includes("client");
  const canStartCompany =
    !id && !history && hasCompanyRole && permissions.isSuccess && !canManage;
  const startingCompany =
    canStartCompany && !requestedDraft && companyDraftLocation === locationKey;
  const candidates = useQuery({
    ...changeCandidatesQuery(
      actor,
      requestedDraft ? { jobId: initialJob, claimId: initialClaim } : undefined,
    ),
    enabled:
      online &&
      (requestedDraft ||
        (!id &&
          !history &&
          (edit === null || needCaseCandidates || startingCompany))),
  });
  const selected = id && detail.isSuccess ? detail.data[0] : undefined;
  const options = candidates.isSuccess ? candidates.data : [];
  const companyOptions = options.filter(
    ({ company_change_editable }) => company_change_editable,
  );
  const legacyOptions = options.filter(
    ({ company_change_editable }) => !company_change_editable,
  );
  const companyReview = selected?.review_mode === "management";
  const cancellable = options.filter(
    (item) => !item.customer_view && !item.shared_schedule_only,
  );
  const lecturerNames = new Map(
    options.map((candidate) => [candidate.claim_id, candidate.lecturer_name]),
  );
  const selectedLecturer =
    selected &&
    (selected.lecturer_name ?? lecturerNames.get(selected.claim_id));
  const visibleChanges = desk.isSuccess ? desk.data.items : [];
  function selectView(showHistory: boolean) {
    navigation.reset();
    setCompanyDraftLocation(undefined);
    setEdit(undefined);
    setStartingCancellation(false);
    setNeedCaseCandidates(false);
    setParams(showHistory ? { view: "history" } : {});
  }
  const draftOptions =
    requestedDraft && initialJob
      ? legacyOptions.filter(({ current }) => current.job_id === initialJob)
      : legacyOptions;
  const matchingLegacy = draftOptions.find(
    ({ claim_id }) => !initialClaim || claim_id === initialClaim,
  );
  const companyDraftOptions = requestedDraft
    ? companyOptions.filter(
        ({ claim_id, current }) =>
          (!initialClaim || claim_id === initialClaim) &&
          (!initialJob || current.job_id === initialJob),
      )
    : companyOptions;
  const matchingCompany =
    requestedDraft && !matchingLegacy && companyDraftOptions.length > 0;
  const matchingCandidate = matchingLegacy || matchingCompany;
  const initialCorrection =
    requestedDraft &&
    initialJob &&
    !startingCancellation &&
    !matchingLegacy?.customer_view
      ? matchingLegacy?.can_direct_schedule_correct
        ? "schedule"
        : matchingLegacy?.can_direct_fee_correct
          ? "fee"
          : undefined
      : undefined;
  const canStartLegacy =
    roles.isSuccess &&
    (canManage ||
      canTeach ||
      (hasCompanyRole &&
        companyOptions.length > 0 &&
        legacyOptions.length > 0));
  const openCompanyDraft =
    matchingCompany || (startingCompany && companyDraftOptions.length > 0);
  const openCompanyFallback =
    startingCompany && candidates.isSuccess && !companyDraftOptions.length;
  const draftOpen =
    (changes.isSuccess && (edit !== undefined || openCompanyFallback)) ||
    (requestedDraft &&
      !matchingCompany &&
      (!candidates.isSuccess || matchingLegacy !== undefined));
  function closeDraft() {
    setCompanyDraftLocation(undefined);
    setEdit(undefined);
    setStartingCancellation(false);
    if (requestedDraft || initialClaim || initialJob) {
      const next = new URLSearchParams(params);
      next.delete("new");
      next.delete("claim");
      next.delete("job");
      setParams(next, { replace: true });
    }
  }
  return (
    <>
      <PageHeading
        title={selected?.original.title ?? t("title")}
        description={
          companyReview
            ? companyText("reviewDescription")
            : t(selected ? "intro" : "deskIntro")
        }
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
            {changes.isSuccess && canStartCompany && !requestedDraft && (
              <Button
                type="button"
                variant="secondary"
                disabled={!online}
                aria-busy={startingCompany && candidates.isFetching}
                onClick={() => {
                  if (startingCompany && candidates.isFetching) return;
                  if (startingCompany && candidates.isError) {
                    void candidates.refetch();
                  } else {
                    setCompanyDraftLocation(locationKey);
                  }
                }}
              >
                <GitCompareArrows size={17} aria-hidden="true" />
                {companyText("title")}
              </Button>
            )}
            {openCompanyDraft && (
              <CompanyAssignmentChangeLauncher
                candidates={companyDraftOptions}
                initialClaim={matchingCompany ? initialClaim : undefined}
                routeOpen
                hideTrigger
                onRouteClose={closeDraft}
              />
            )}
            {changes.isSuccess &&
              !id &&
              !history &&
              canStartLegacy &&
              (companyOptions.length === 0 || legacyOptions.length > 0) && (
                <Button
                  disabled={
                    !online ||
                    (candidates.isSuccess && !legacyOptions.length) ||
                    (requestedDraft && !matchingLegacy)
                  }
                  onClick={() => {
                    setCompanyDraftLocation(undefined);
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
      {selected &&
        !companyReview &&
        !selected.retire_session_id &&
        !selected.direct_fee_correction &&
        !selected.direct_schedule_correction && (
          <p className="muted">{t("scopeHint")}</p>
        )}
      <div className="changes-desk-navigation">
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
        {lmsAvailable && (
          <Button asChild variant="secondary">
            <Link to="/delivery">{t("classLog")}</Link>
          </Button>
        )}
      </div>
      {!online && <Notice kind="error">{t("offline")}</Notice>}
      {requestedDraft &&
        candidates.isSuccess &&
        !matchingCandidate &&
        !draftOpen && (
          <div className="changes-unavailable">
            <Notice kind="error">{t("assignmentUnavailable")}</Notice>
            <Button type="button" variant="secondary" onClick={closeDraft}>
              {t("overview")}
            </Button>
          </div>
        )}
      {changes.isPending ? (
        <Loading />
      ) : changes.isError || (id && !selected) ? (
        <ErrorState retry={() => void changes.refetch()} />
      ) : selected ? (
        <div className="section-stack">
          <section className="panel changes-summary">
            <span className={`badge changes-status-${selected.status}`}>
              {t(
                selected.awaiting_coordination
                  ? "coordinationStatus"
                  : selected.status,
              )}
            </span>
            {companyReview && (
              <span className="badge">{companyText("companyRequest")}</span>
            )}
            {selected.shared_schedule_only && selectedLecturer && (
              <p className="muted">
                {t("sharedLecturer", { name: selectedLecturer })}
              </p>
            )}
            <p className="changes-authored">{selected.reason}</p>
            {selected.direct_fee_correction && (
              <>
                <h2>{t("feeCorrection")}</h2>
                {!selected.customer_view && (
                  <p className="muted">{t("retirementAgreement")}</p>
                )}
              </>
            )}
            {selected.direct_schedule_correction && (
              <>
                <h2>{t("scheduleCorrection")}</h2>
                {!selected.customer_view && (
                  <p className="muted">{t("retirementAgreement")}</p>
                )}
              </>
            )}
            {selected.retire_session_id && (
              <>
                <h2>{t("retirement")}</h2>
                {selected.retired_session && (
                  <p>
                    <strong>{t("retirementSession")}</strong>{" "}
                    {dateTimeRange(
                      selected.retired_session.starts_at,
                      selected.retired_session.ends_at,
                      i18n.language,
                      selected.original.time_zone,
                    )}
                  </p>
                )}
                {!selected.customer_view && (
                  <p className="muted">{t("retirementAgreement")}</p>
                )}
              </>
            )}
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
                      "title",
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
                    .filter((field) => {
                      if (companyReview)
                        return (
                          ["title", "sessions", "location", "scope"].includes(
                            field,
                          ) &&
                          JSON.stringify(selected.original[field]) !==
                            JSON.stringify(selected.proposed[field])
                        );
                      if (field === "title") return false;
                      if (selected.direct_fee_correction)
                        return (
                          !selected.customer_view &&
                          ["amount", "total_amount", "rate_unit"].includes(
                            field,
                          )
                        );
                      if (
                        selected.retire_session_id ||
                        selected.direct_schedule_correction
                      )
                        return (
                          field === "sessions" ||
                          (!selected.customer_view &&
                            ["amount", "total_amount", "rate_unit"].includes(
                              field,
                            ))
                        );
                      if (selected.shared_schedule_only)
                        return (
                          field === "sessions" ||
                          (!selected.customer_view &&
                            (field === "terms" ||
                              field === "amount" ||
                              field === "total_amount") &&
                            selected.original[field] !==
                              selected.proposed[field])
                        );
                      return (
                        !selected.customer_view ||
                        ["sessions", "location", "scope"].includes(field)
                      );
                    })
                    .filter(
                      (field) =>
                        field !== "location" ||
                        !selected.original.location_hidden,
                    )
                    .map((field) => (
                      <tr key={field}>
                        <th scope="row">
                          {field === "title"
                            ? companyText("assignmentTitle")
                            : t(field === "cancel" ? "cancelCourse" : field)}
                        </th>
                        <td>
                          <Value snapshot={selected.original} field={field} />
                        </td>
                        <td>
                          <Value snapshot={selected.proposed} field={field} />
                        </td>
                      </tr>
                    ))}
                  {companyReview &&
                    selected.customer_price &&
                    JSON.stringify(selected.customer_price.original) !==
                      JSON.stringify(selected.customer_price.proposed) && (
                      <tr>
                        <th scope="row">{companyText("pricing")}</th>
                        <td>
                          <CompanyAssignmentPriceValue
                            price={selected.customer_price.original}
                          />
                        </td>
                        <td>
                          <CompanyAssignmentPriceValue
                            price={selected.customer_price.proposed}
                          />
                        </td>
                      </tr>
                    )}
                </tbody>
              </table>
            </div>
          </section>
          {companyReview ? (
            <CompanyAssignmentChangeReview
              key={`${selected.id}:${selected.version}`}
              change={selected}
            />
          ) : (
            <DetailActions
              key={`${selected.id}:${selected.version}`}
              change={selected}
            />
          )}
          <section className="panel changes-history">
            <h2>{t("history")}</h2>
            <ol>
              {selected.events.map((event, index) => (
                <li key={index}>
                  <strong>
                    {companyReview &&
                    ["submitted", "approved", "rejected"].includes(event.action)
                      ? companyText(`action_${event.action}`)
                      : t(`action_${event.action}`)}
                  </strong>{" "}
                  · {event.actor_name}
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
        <div className="changes-overview">
          {!history && (
            <div className="changes-desk-actions">
              <AssignmentCaseActions
                actor={actor}
                canTeach={canTeach}
                canManage={canManage}
                candidates={options}
                onChooseCover={() => setNeedCaseCandidates(true)}
                coverLoading={candidates.isPending}
                coverFailed={candidates.isError}
                retryCover={() => void candidates.refetch()}
                startCancellation={
                  canManage &&
                  online &&
                  (!candidates.isSuccess || cancellable.length)
                    ? () => {
                        setCompanyDraftLocation(undefined);
                        setStartingCancellation(true);
                        setEdit(null);
                      }
                    : undefined
                }
              />
            </div>
          )}
          {visibleChanges.length > 0 && (
            <div className="changes-cards">
              {visibleChanges.map((change) => {
                const lecturer =
                  change.lecturer_name ?? lecturerNames.get(change.claim_id);
                return (
                  <article className="panel" key={change.id}>
                    <div className="section-heading">
                      <GitCompareArrows className="blue" aria-hidden="true" />
                      {change.review_mode === "management" && (
                        <small>{companyText("companyRequest")}</small>
                      )}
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
                    {change.shared_schedule_only && lecturer && (
                      <p className="muted">
                        {t("sharedLecturer", {
                          name: lecturer,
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
                );
              })}
            </div>
          )}
          {!visibleChanges.length && (
            <section className="panel">
              <p>{t(history ? "noPastAmendments" : "empty")}</p>
              {!history && candidates.isSuccess && !options.length && (
                <p className="muted">{t("noAssignments")}</p>
              )}
            </section>
          )}
          <CasePageNavigation
            navigation={navigation}
            nextCursor={desk.isSuccess ? desk.data.next_cursor : null}
          />
          {startingCompany && candidates.isPending && <Loading />}
          {startingCompany && candidates.isError && (
            <ErrorState retry={() => void candidates.refetch()} />
          )}
          <AssignmentCaseLog
            actor={actor}
            history={history}
            changes={visibleChanges}
          />
        </div>
      )}
      {!id && desk.isError && <CasePageNavigation navigation={navigation} />}
      <Dialog
        open={draftOpen}
        closeDisabled={savingDraft}
        wide
        onOpenChange={(open) => {
          if (!open) closeDraft();
        }}
        title={t(
          startingCancellation
            ? "startCancellation"
            : initialCorrection
              ? "newCorrection"
              : edit
                ? "edit"
                : "new",
        )}
        description={t(initialCorrection ? "correctionIntro" : "intro")}
      >
        {draftOpen &&
          (!edit && candidates.isError ? (
            <ErrorState retry={() => void candidates.refetch()} />
          ) : !edit && candidates.isPending ? (
            <Loading />
          ) : (
            <ChangeForm
              candidates={
                edit ? [] : startingCancellation ? cancellable : draftOptions
              }
              original={edit ?? undefined}
              initialClaim={startingCancellation ? undefined : initialClaim}
              initialCorrection={initialCorrection}
              initialCancel={startingCancellation}
              canManageSchedule={canManage}
              onSavingChange={setSavingDraft}
              onDone={(change) => {
                if (change) {
                  setCompanyDraftLocation(undefined);
                  setEdit(undefined);
                  setStartingCancellation(false);
                  void navigate(`/changes/${change}`);
                } else closeDraft();
              }}
            />
          ))}
      </Dialog>
    </>
  );
}
/** Existing job details call this with an authorised claim identifier. It links
 * to the same persisted amendments rather than creating a second workflow. */
export function AssignmentAmendments({
  actor,
  claimId,
  hideCreate = false,
}: {
  actor: string;
  claimId: string;
  hideCreate?: boolean;
}) {
  const { t } = useTranslation("changes");
  const navigation = useCasePageNavigation(`${actor}:${claimId}`);
  const changes = useQuery(
    changeCasePageQuery(actor, {
      history: null,
      claimId,
      cursor: navigation.cursor,
    }),
  );
  if (changes.isError)
    return (
      <>
        <ErrorState retry={() => void changes.refetch()} />
        <CasePageNavigation navigation={navigation} />
      </>
    );
  if (changes.isPending) return <Loading />;
  const relevant = changes.data.items;
  if (hideCreate && !relevant.length && !navigation.hasPrevious) return null;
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
      <CasePageNavigation
        navigation={navigation}
        nextCursor={changes.data.next_cursor}
      />
      {!hideCreate && (
        <TextLink to={`/changes?claim=${claimId}&new=1`}>{t("new")}</TextLink>
      )}
    </section>
  );
}
