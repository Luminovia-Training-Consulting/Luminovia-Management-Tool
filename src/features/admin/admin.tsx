import { nativeRead } from "../../lib/native-read";
import {
  adjustedScheduleQuote,
  type SchedulePriceAdjustment,
} from "./schedule-price-adjustments";
import { SessionScroll } from "../../components/session-scroll";
/**
 * Offer editor for standalone jobs and jobs derived from a course run. Retain the reviewed
 * source while editing; the server checks actual sessions and prices on save.
 */
import { templatePlanningBudgetQuery } from "../operations/data";
import type { CourseTemplatePlanningBudget } from "../operations/course-building-block-schema";
import { currencyCodes } from "../../lib/currencies.ts";
import { PublishOfferDraft } from "../jobs/publish-draft";
import { checkJobSessions, resolveJobSessions } from "../jobs/session-schedule";
import {
  lazy,
  Suspense,
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  type FieldError,
  type FieldErrors,
  useFieldArray,
  useForm,
  useWatch,
} from "react-hook-form";
import { z } from "zod";
import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useSearchParams } from "react-router-dom";
import { Plus, Trash2 } from "lucide-react";
import { DateTime } from "luxon";
import {
  CourseCommissionField,
  CourseShareModeField,
  RoleFeePreview,
} from "../commercial/pricing";

import {
  trainingCommercialPresets,
  trainingCommercialPresetsKey,
} from "../commercial/training-commercial-api";
import {
  countTeachingDays,
  scheduledRateQuote,
} from "../commercial/scheduled-rate";
import {
  commissionAccessQuery,
  commissionKeys,
  authoredPlatformShareDefault,
  fixedDailyPlatformSplit,
  parseCourseCommission,
} from "../commercial/commission-api";
import "../commercial/platform-i18n";
import { BuildingBlockReference } from "../operations/building-blocks";
import { orgQuery } from "../operations/data";
import {
  type CourseRunJobDefaults,
  courseRunJobDefaultsQuery,
  courseOfferSaveKey,
} from "../operations/building-blocks-api";
import {
  courseRecordId,
  courseTemplateFormSchema,
  templateTeachingUnitMinutes,
  type CourseRunOfferPayload,
} from "../operations/course-building-block-schema";
import {
  offerInput as schema,
  type OfferInput as Values,
  type OfferDraftSnapshot,
} from "./offer-creator-draft-schema";
import type { OfferDraftEditor } from "./offer-creator-drafts";
import { DraftSaveBar } from "../operations/course-creator-drafts";
import { CourseDraftCloseDialog } from "../operations/course-draft-close-dialog";
import { useDraftNavigation } from "../operations/use-draft-navigation";
import {
  defaultClaimDeadline,
  validClaimDeadline,
} from "./offer-claim-deadline";
import "./offer-draft-library.css";
import "./course-i18n";
import "../jobs/lifecycle-i18n";
import "../jobs/briefing-i18n";
import "../taxonomy/i18n";
import { selectableTopics } from "../taxonomy/selection";
import { useAuth } from "../auth/auth-context";
import { permissionsQuery, profileQuery, topicsQuery } from "../../lib/queries";
import { db } from "../../lib/supabase";
import { dateTimeRange, money, validZone, zonedInstant } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";

declare const __PORTAL_INTERNAL_EDITION__: boolean;

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
const TrainingCoursePreset = lazy(() =>
  import("../commercial/training-course-preset").then(
    ({ TrainingCoursePreset }) => ({ default: TrainingCoursePreset }),
  ),
);

const RemovalAppealsPanel = lazy(async () => {
  const { RemovalAppealsPanel } = await import("../jobs/removal-appeals");
  return { default: RemovalAppealsPanel };
});
// The publishing board and its drag-and-drop runtime only belong to the board route.
const OfferBoard = lazy(async () => {
  const { OfferBoard } = await import("../jobs/board");
  return { default: OfferBoard };
});
const OfferCreatorDrafts = lazy(() => import("./offer-creator-drafts"));
const TrainingBlockImportPanel = lazy(async () => {
  const { TrainingBlockImportPanel } =
    await import("../training-block-import/admin");
  return { default: TrainingBlockImportPanel };
});

type CourseOfferSource = CourseRunJobDefaults & {
  planningBudget?: CourseTemplatePlanningBudget;
  returnToCourse?: boolean;
  startAtCompensation?: boolean;
};
const offerSteps = ["detailsStep", "compensationStep", "reviewStep"] as const;
type OfferStep = (typeof offerSteps)[number];
const detailsFields = [
  "title",
  "description",
  "terms",
  "customer_name",
  "organisation",
  "delivery_type",
  "location",
  "time_zone",
  "topic_ids",
  "sessions",
] satisfies (keyof Values)[];
const compensationFields = [
  "amount",
  "total_amount",
  "rate_unit",
  "currency",
] satisfies (keyof Values)[];

function sessionFieldError(error?: FieldError) {
  return error?.type === "schedule" ? error.message : Boolean(error);
}

/** Create the complete offer and bind a course-derived request to its reviewed source revision. */
function JobForm({
  courseRun: initialSource,
  draft,
}: {
  courseRun?: CourseOfferSource;
  draft: OfferDraftEditor;
}) {
  // Keep the reviewed source stable while editing money. A background refetch
  // must not silently replace the schedule or bypass the server revision check.
  const [courseRun] = useState(initialSource);
  const planningBudget = courseRun?.planningBudget;
  const templateBudgetTotal =
    (planningBudget?.rate_unit ?? "fixed_total") === "fixed_total"
      ? planningBudget?.amount
      : undefined;
  const [step, setStep] = useState<OfferStep>(
    courseRun?.startAtCompensation ? "compensationStep" : "detailsStep",
  );
  const stepIndex = offerSteps.indexOf(step);
  const stepId = useId();
  const stepHeadings = useRef<Partial<Record<OfferStep, HTMLHeadingElement>>>(
    {},
  );
  const pendingStepFocus = useRef<(() => void) | null>(null);
  const schedule = useRef<HTMLFieldSetElement>(null);
  const scheduleErrorId = `${stepId}-schedule-error`;
  function goToStep(
    target: OfferStep,
    focus: () => void = () => stepHeadings.current[target]?.focus(),
  ) {
    if (target === step) {
      focus();
      return;
    }
    pendingStepFocus.current = focus;
    setStep(target);
  }
  useLayoutEffect(() => {
    const focus = pendingStepFocus.current;
    pendingStepFocus.current = null;
    focus?.();
  }, [step]);
  const { t, i18n } = useTranslation();
  const courseText = useTranslation("courseOffer").t;
  const draftText = useTranslation("courseCreator").t;
  const lifeText = useTranslation("jobLifecycle").t;
  const briefingText = useTranslation("jobBriefing").t;
  const { t: priceText } = useTranslation("platform");
  const { t: trainingPriceText } = useTranslation("trainingCommercial");
  const { session } = useAuth();
  const actor = session!.user.id;
  const pricing = useQuery(commissionAccessQuery(actor));
  const fullFinance = Boolean(pricing.data?.can_manage_gross);
  const scopedPricing = Boolean(pricing.data?.can_manage_own_course_pricing);
  const canSetShare = fullFinance || scopedPricing;
  const [dailyShareInput, setDailyShareInput] = useState<string | null>(
    draft.restored?.values.platform_daily_amount ?? null,
  );
  const [fixedShareInput, setFixedShareInput] = useState<string | null>(
    draft.restored?.values.platform_fixed_amount ?? null,
  );
  const [lecturerDailyInput, setLecturerDailyInput] = useState<string | null>(
    draft.restored?.values.lecturer_daily_amount ?? null,
  );
  const legacyBlankShare =
    draft.restored?.commission === "" &&
    dailyShareInput === null &&
    fixedShareInput === null &&
    draft.restored.values.platform_daily_amount === undefined &&
    draft.restored.values.total_amount != null;
  const defaultOfferShare = legacyBlankShare
    ? undefined
    : authoredPlatformShareDefault(pricing.data);
  const defaultShare = defaultOfferShare?.toString() ?? "";
  const [enteredCommission, setCommission] = useState<string | null>(
    draft.restored?.commission || null,
  );
  const commission = enteredCommission ?? defaultShare;
  // An old draft with an entered amount and no explicit split keeps its
  // reviewed basis. New drafts record the explicit default before autosave.
  const authorisedShare = canSetShare ? commission || defaultShare : "";
  const [appliedPreset, setAppliedPreset] = useState<
    | (NonNullable<OfferDraftSnapshot["preset"]> & {
        configuration?: { unit_minutes: number };
      })
    | null
  >(draft.restored?.preset ?? null);
  const presetOrganisation = courseRun?.organisation_id;
  const restoredPresets = useQuery({
    queryKey: trainingCommercialPresetsKey(actor, presetOrganisation ?? ""),
    queryFn: () => trainingCommercialPresets(presetOrganisation!),
    enabled: Boolean(
      fullFinance &&
      presetOrganisation &&
      appliedPreset &&
      !appliedPreset.configuration,
    ),
    retry: false,
  });
  const presetUnitMinutes = appliedPreset
    ? (appliedPreset.configuration?.unit_minutes ??
      restoredPresets.data?.find(
        ({ id, revision }) =>
          id === appliedPreset.id && revision === appliedPreset.revision,
      )?.configuration.unit_minutes ??
      null)
    : templateTeachingUnitMinutes;
  const [reviewedSource, setReviewedSource] = useState(
    draft.restored?.source_revision ?? courseRun?.source_revision ?? null,
  );
  const staleDraft = Boolean(
    courseRun && reviewedSource !== courseRun.source_revision,
  );

  const [internalPreference, setInternalPreference] = useState(
    draft.restored?.internal_only ?? false,
  );
  const internalOnly = Boolean(
    courseRun && (courseRun.company_only_course || internalPreference),
  );
  const hasCompanyRoster = Boolean(
    courseRun?.organisation_id && courseRun.has_company_lecturers,
  );
  // An internal-only draft must not silently become billable if its roster disappears.
  const internalOfferBlocked = internalOnly && !hasCompanyRoster;
  const usesDailyShare =
    !internalOnly && canSetShare && dailyShareInput !== null;
  const usesFixedShare =
    !internalOnly && canSetShare && fixedShareInput !== null;
  const usesFixedRule = usesDailyShare || usesFixedShare;
  const gross =
    !internalOnly &&
    (fullFinance || (scopedPricing && authorisedShare !== "") || usesFixedRule);
  const percent =
    gross && !usesFixedRule ? parseCourseCommission(authorisedShare) : null;
  const organisations = useQuery({ ...orgQuery(actor), enabled: !courseRun });
  const courseCompanyId = courseRun?.organisation_id;
  const courseCompanyZone = useQuery({
    queryKey: ["offer-company-zone", actor, courseCompanyId],
    enabled: Boolean(courseCompanyId),
    queryFn: async ({ signal }) => {
      const zone = await nativeRead<string | null>(
        "organisation_directory",
        { p_lookup: "zone", company: courseCompanyId! },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || zone !== undefined)
        return zone as string | null;
      const { data, error } = await db()
        .from("organisations")
        .select("time_zone")
        .eq("id", courseCompanyId!)
        .is("archived_at", null)
        .abortSignal(signal)
        .maybeSingle();
      if (error) throw error;
      return data?.time_zone ?? null;
    },
  });
  const profile = useQuery(profileQuery(actor));
  const restoredValues = draft.restored?.values;
  // Persist the wall-time zone with manual and restored deadlines. Older drafts
  // used the teaching zone, so restoring one preserves its meaning.
  const [deadlineOverrideZone, setDeadlineOverrideZone] = useState(
    restoredValues
      ? (restoredValues.claim_deadline_time_zone ?? restoredValues.time_zone)
      : null,
  );
  const online = useOnline();
  const [openedTopics, setOpenedTopics] = useState(false);
  // Course-backed offers inherit requirements. Standalone offers can start
  // without the directory, while a restored selection still resolves its labels.
  const restoringTopics = Boolean(
    !courseRun && restoredValues?.topic_ids.length,
  );
  const topics = useQuery({
    ...topicsQuery,
    enabled: !courseRun && (openedTopics || restoringTopics),
  });
  const client = useQueryClient();
  const [invalidTime, setInvalidTime] = useState(false);
  const [done, setDone] = useState(false);
  const [publishedDraft, setPublishedDraft] = useState(false);
  const [reviewOnSave, setReviewOnSave] = useState(false);
  const [createdId, setCreatedId] = useState<string | null>(null);
  const validateOffer = zodResolver(
    courseRun
      ? schema.extend({
          description: courseTemplateFormSchema.shape.description,
          amount: internalOnly
            ? z.union([z.number(), z.nan()])
            : schema.shape.amount,
          total_amount: internalOnly
            ? z.union([z.number(), z.nan()])
            : schema.shape.total_amount,
        })
      : schema.extend({ terms: schema.shape.terms.min(1) }),
  );
  const [pricingAdjustments, setPricingAdjustments] = useState<
    SchedulePriceAdjustment[]
  >(draft.restored?.values.pricing_adjustments ?? []);
  const [maxUnitsPerDay, setMaxUnitsPerDay] = useState(
    draft.restored?.values.max_units_per_day ?? "",
  );
  function usesAdjustments(basis: Values["rate_unit"]) {
    if (basis !== "per_teaching_unit" && basis !== "per_hour") return false;
    return (
      (basis === "per_teaching_unit" && Boolean(maxUnitsPerDay)) ||
      pricingAdjustments.some(
        (entry) =>
          entry &&
          ((basis === "per_teaching_unit" && Boolean(entry.units)) ||
            Boolean(entry.breakMinutes) ||
            (entry.breaks?.length ?? 0) > 0),
      )
    );
  }
  // Standalone form rows can be edited in any order. Keep the inputs on their
  // own rows and only reorder them alongside the sorted sessions for saving.
  function orderedAdjustments(rows: Values["sessions"]) {
    if (courseRun) return pricingAdjustments;
    return rows
      .map(({ starts_at }, index) => ({ starts_at, index }))
      .sort((a, b) => a.starts_at.localeCompare(b.starts_at))
      .map(({ index }) => pricingAdjustments[index]);
  }
  function withSchedulePrice(values: Values): Values {
    if (internalOnly) return values;
    if (values.rate_unit === "fixed_total")
      return { ...values, amount: values.total_amount };
    const sessions =
      courseRun?.sessions ??
      resolveJobSessions(values.sessions, values.time_zone);
    const quote =
      usesAdjustments(values.rate_unit) && values.rate_unit !== "per_day"
        ? adjustedScheduleQuote(
            values.amount,
            values.rate_unit,
            sessions,
            values.time_zone,
            presetUnitMinutes,
            orderedAdjustments(values.sessions),
            values.rate_unit === "per_teaching_unit" ? maxUnitsPerDay : "",
          )
        : scheduledRateQuote(
            values.amount,
            values.rate_unit,
            sessions,
            values.time_zone,
            presetUnitMinutes,
          );
    return { ...values, total_amount: quote?.total ?? Number.NaN };
  }
  const {
    register,
    handleSubmit,
    trigger,
    control,
    reset,
    setValue,
    setError,
    setFocus,
    getValues,
    formState: { errors },
  } = useForm<Values>({
    shouldFocusError: false,
    resolver: (values, context, options) =>
      validateOffer(withSchedulePrice(values), context, options),
    defaultValues: draft.restored
      ? {
          ...draft.restored.values,
          publish: false,
          // A fixed-price offer has one editable amount even when a legacy
          // draft was saved with two fields.
          amount:
            (draft.restored.values.rate_unit === "fixed_total"
              ? draft.restored.values.total_amount
              : draft.restored.values.amount) ?? Number.NaN,
          total_amount: draft.restored.values.total_amount ?? Number.NaN,
        }
      : {
          title: courseRun?.title ?? "",
          description: courseRun?.description ?? "",
          customer_name: courseRun?.customer_name ?? "",
          organisation: courseRun?.organisation_id ?? "",
          delivery_type: courseRun?.delivery_type ?? "online",
          location: courseRun?.location ?? "",
          time_zone: courseRun?.time_zone ?? "Europe/Berlin",
          amount: courseRun?.planningBudget?.amount ?? Number.NaN,
          total_amount: templateBudgetTotal ?? Number.NaN,
          currency: courseRun?.planningBudget?.currency ?? "EUR",
          rate_unit: courseRun?.planningBudget?.rate_unit ?? "fixed_total",
          terms: "",
          publish: false,
          requires_contract: !internalOnly,
          claim_deadline: "",
          topic_ids: courseRun?.topic_ids ?? [],
          sessions: courseRun
            ? courseRun.sessions.map((session) => ({
                starts_at: DateTime.fromISO(session.starts_at)
                  .setZone(courseRun.time_zone)
                  .toFormat("yyyy-MM-dd'T'HH:mm"),
                ends_at: DateTime.fromISO(session.ends_at)
                  .setZone(courseRun.time_zone)
                  .toFormat("yyyy-MM-dd'T'HH:mm"),
              }))
            : Array.from({ length: 5 }, (_, i) => {
                const d = DateTime.now()
                  .setZone("Europe/Berlin")
                  .plus({ days: i + 7 });
                return {
                  starts_at: d
                    .set({ hour: 9, minute: 0 })
                    .toFormat("yyyy-MM-dd'T'HH:mm"),
                  ends_at: d
                    .set({ hour: 15, minute: 0 })
                    .toFormat("yyyy-MM-dd'T'HH:mm"),
                };
              }),
        },
  });
  const rateUnit = useWatch({ control, name: "rate_unit" });
  const hasAdjustments = usesAdjustments(rateUnit);
  const presetAdjustmentConflict = Boolean(
    appliedPreset && hasAdjustments && !internalOnly,
  );
  const showUnitRate = rateUnit !== "fixed_total";
  const watchedRate = useWatch({ control, name: "amount" });
  const flatTotal = useWatch({ control, name: "total_amount" });
  const watchedCurrency = useWatch({ control, name: "currency" });
  const selectedTopicIds = useWatch({ control, name: "topic_ids" });
  const valuesTimeZone = useWatch({ control, name: "time_zone" });
  const selectedOrganisation = useWatch({ control, name: "organisation" });
  const sessionInputs = useWatch({
    control,
    name: "sessions",
    disabled: !!courseRun,
  });
  const pricingSessions = useMemo(() => {
    if (courseRun) return courseRun.sessions;
    const sorted = resolveJobSessions(sessionInputs, valuesTimeZone);
    if (!sorted) return null;
    const byStart = new Map(sorted.map((slot) => [slot.starts_at, slot]));
    return sessionInputs.map((row) =>
      byStart.get(zonedInstant(row.starts_at, valuesTimeZone)!)!,
    );
  }, [courseRun, sessionInputs, valuesTimeZone]);
  const scheduledPrice =
    rateUnit !== "fixed_total" && !internalOnly
      ? hasAdjustments && rateUnit !== "per_day"
        ? adjustedScheduleQuote(
            watchedRate,
            rateUnit,
            pricingSessions,
            valuesTimeZone,
            presetUnitMinutes,
            pricingAdjustments,
            rateUnit === "per_teaching_unit" ? maxUnitsPerDay : "",
          )
        : scheduledRateQuote(
            watchedRate,
            rateUnit,
            pricingSessions,
            valuesTimeZone,
            presetUnitMinutes,
          )
      : null;
  const watchedTotal = showUnitRate
    ? (scheduledPrice?.total ?? Number.NaN)
    : flatTotal;
  const dailyShareAvailable =
    __PORTAL_INTERNAL_EDITION__ &&
    !appliedPreset &&
    (fullFinance || Boolean(courseRun)) &&
    Boolean(courseRun ? courseRun.organisation_id : selectedOrganisation);
  const dailyShareAmount =
    dailyShareInput !== null && /^\d+(?:\.\d{1,2})?$/.test(dailyShareInput)
      ? Number(dailyShareInput)
      : Number.NaN;
  const teachingDays = useMemo(
    () =>
      (usesDailyShare || usesFixedShare) && pricingSessions
        ? countTeachingDays(pricingSessions, valuesTimeZone)
        : null,
    [pricingSessions, usesDailyShare, usesFixedShare, valuesTimeZone],
  );
  const dailySplit =
    usesDailyShare && dailyShareAvailable
      ? fixedDailyPlatformSplit(watchedTotal, dailyShareAmount, teachingDays)
      : null;
  const lecturerDailyCents =
    lecturerDailyInput !== null &&
    /^\d+(?:\.\d{1,2})?$/.test(lecturerDailyInput)
      ? Math.round(Number(lecturerDailyInput) * 100)
      : Number.NaN;
  const fixedAmount =
    lecturerDailyInput !== null
      ? teachingDays &&
        Number.isSafeInteger(lecturerDailyCents) &&
        Number.isFinite(watchedTotal)
        ? (Math.round(watchedTotal * 100) - lecturerDailyCents * teachingDays) /
          100
        : Number.NaN
      : fixedShareInput !== null && /^\d+(?:\.\d{1,2})?$/.test(fixedShareInput)
        ? Number(fixedShareInput)
        : Number.NaN;
  const fixedSplit =
    usesFixedShare && dailyShareAvailable && watchedTotal > 0
      ? fixedDailyPlatformSplit(watchedTotal, fixedAmount, 1)
      : null;
  const invalidFixedShare = usesFixedShare && !fixedSplit;
  const invalidDailyShare = usesDailyShare && !dailySplit;
  const [showDailyShareError, setShowDailyShareError] = useState(false);
  const sharePayload = fixedSplit
    ? { platform_share_fixed_total: fixedAmount }
    : dailySplit
      ? { platform_share_per_teaching_day: dailyShareAmount }
      : {};
  const companyZone = courseRun
    ? courseCompanyZone.data
    : organisations.data?.find(
        (item) => item.id === selectedOrganisation && !item.archived_at,
      )?.time_zone;
  const deadlineZone =
    deadlineOverrideZone ??
    [companyZone, profile.data?.time_zone, valuesTimeZone].find(
      (zone) => zone && validZone(zone),
    ) ??
    valuesTimeZone;
  const suggestedDeadline =
    deadlineOverrideZone === null
      ? defaultClaimDeadline(
          courseRun?.sessions ??
            sessionInputs.map(({ starts_at }) => ({
              starts_at: zonedInstant(starts_at, valuesTimeZone),
            })),
          deadlineZone,
        )
      : null;
  useEffect(() => {
    if (
      suggestedDeadline !== null &&
      getValues("claim_deadline") !== suggestedDeadline
    ) {
      setValue("claim_deadline", suggestedDeadline);
    }
  }, [getValues, setValue, suggestedDeadline]);
  const { fields, append, remove } = useFieldArray({
    control,
    name: "sessions",
  });
  // Watch the unfinished form, including incomplete numeric and date fields.
  useWatch({ control });
  function currentSnapshot(values?: Values): OfferDraftSnapshot {
    const form = values ?? getValues();
    const amount =
      form.rate_unit === "fixed_total" ? form.total_amount : form.amount;
    // Restored presets briefly need their exact stored configuration. Keep
    // the provisional amount while resolving it instead of saving a blank draft.
    const total =
      values?.total_amount ??
      (rateUnit === "per_teaching_unit" &&
      appliedPreset &&
      !appliedPreset.configuration &&
      restoredPresets.isPending
        ? form.total_amount
        : watchedTotal);
    return {
      values: {
        ...form,
        claim_deadline: suggestedDeadline ?? form.claim_deadline,
        claim_deadline_time_zone: validZone(deadlineZone)
          ? deadlineZone
          : undefined,
        amount: Number.isFinite(amount) ? amount : null,
        total_amount: Number.isFinite(total) ? total : null,
        capacity: 1,
        platform_daily_amount: usesDailyShare ? dailyShareInput : undefined,
        platform_fixed_amount: usesFixedShare ? fixedShareInput : undefined,
        lecturer_daily_amount: usesFixedShare ? lecturerDailyInput : undefined,
        max_units_per_day: maxUnitsPerDay,
        pricing_adjustments: Array.from(
          pricingAdjustments,
          (entry) => entry ?? { units: "", breakMinutes: "" },
        ),
      },
      commission: usesFixedRule ? "" : authorisedShare,
      internal_only: internalOnly,
      preset: appliedPreset && {
        id: appliedPreset.id,
        name: appliedPreset.name,
        currency: appliedPreset.currency,
        revision: appliedPreset.revision,
      },
      source_revision: reviewedSource,
    };
  }

  const create = useMutation({
    mutationKey: courseRun
      ? courseOfferSaveKey(actor, courseRun.course_run_id)
      : undefined,
    mutationFn: async (values: Values) => {
      requireOnline();
      if (
        staleDraft ||
        internalOfferBlocked ||
        Number.isNaN(percent) ||
        invalidDailyShare ||
        invalidFixedShare ||
        presetAdjustmentConflict ||
        (appliedPreset &&
          !internalOnly &&
          appliedPreset.currency !== values.currency)
      )
        throw new Error("invalid_price");
      setDone(false);
      setPublishedDraft(false);
      setCreatedId(null);
      setInvalidTime(false);
      const sessions = courseRun
        ? courseRun.sessions.map(({ starts_at, ends_at }) => ({
            starts_at,
            ends_at,
          }))
        : resolveJobSessions(values.sessions, values.time_zone);
      if (!sessions) {
        setInvalidTime(true);
        throw new Error("invalid_time");
      }
      const fixedAdjustedPrice =
        hasAdjustments &&
        values.rate_unit !== "fixed_total" &&
        values.rate_unit !== "per_day";
      const {
        publish,
        claim_deadline,
        organisation,
        amount,
        total_amount,
        ...rest
      } = values;
      const deadline = claim_deadline
        ? zonedInstant(claim_deadline, deadlineZone)
        : null;
      if (claim_deadline && !validClaimDeadline(deadline, sessions)) {
        setError("claim_deadline", { type: "validate" });
        throw new Error("invalid_deadline");
      }
      const savedAdjustments = orderedAdjustments(values.sessions);
      const adjustmentNote = fixedAdjustedPrice
        ? [
            i18n.language.startsWith("de")
              ? "Preisberechnung nach Terminen (als Gesamtpreis vereinbart):"
              : "Price calculation by session (agreed as a fixed total):",
            ...(values.rate_unit === "per_teaching_unit" && maxUnitsPerDay
              ? [
                  i18n.language.startsWith("de")
                    ? `Höchstens ${maxUnitsPerDay} Unterrichtseinheiten pro Tag`
                    : `Maximum ${maxUnitsPerDay} teaching units per day`,
                ]
              : []),
            ...sessions.map((_, index) => {
              const entry = savedAdjustments[index];
              return `${i18n.language.startsWith("de") ? "Termin" : "Session"} ${index + 1}: ${values.rate_unit === "per_teaching_unit" && entry?.units ? `${entry.units} ${i18n.language.startsWith("de") ? "Unterrichtseinheiten" : "teaching units"}` : i18n.language.startsWith("de") ? "Einheiten nach Dauer" : "units from duration"}, ${entry?.breaks?.length ? entry.breaks.map(({ start, end }) => `${start}–${end}`).join(", ") + (i18n.language.startsWith("de") ? ` Pause (${values.time_zone})` : ` break (${values.time_zone})`) : `${entry?.breakMinutes || "0"} ${i18n.language.startsWith("de") ? "Minuten Pause" : "minutes break"}`}`;
            }),
          ].join("\n")
        : "";
      const savedTerms = adjustmentNote
        ? `${values.terms.trim()}\n\n${adjustmentNote}`.trim()
        : values.terms;
      if (savedTerms.length > 10000) {
        setError("terms", { type: "maxLength" });
        throw new Error("terms_too_long");
      }
      const base = {
        ...rest,
        terms: savedTerms,
        ...(fixedAdjustedPrice && { rate_unit: "fixed_total" as const }),
        requires_contract: !internalOnly,
        sessions,
        claim_deadline: deadline,
        status: publish ? "published" : "draft",
      };
      if (courseRun) {
        const payload: CourseRunOfferPayload = {
          source_revision: courseRun.source_revision,
          ...(values.title !== courseRun.title.trim()
            ? { title: values.title }
            : {}),
          ...(values.description !== courseRun.description
            ? { description: values.description }
            : {}),
          terms: savedTerms,
          claim_deadline: deadline,
          status: publish ? "published" : "draft",
          ...(internalOnly
            ? { own_lecturers_only: true as const }
            : {
                currency: values.currency,
                rate_unit: fixedAdjustedPrice
                  ? "fixed_total"
                  : values.rate_unit,
                requires_contract: true,
                ...(gross
                  ? {
                      gross_amount: fixedAdjustedPrice ? total_amount : amount,
                      gross_total_amount: total_amount,
                      ...sharePayload,
                    }
                  : {
                      amount: fixedAdjustedPrice ? total_amount : amount,
                      total_amount,
                    }),
              }),
        };
        const receipt = await draft.write(currentSnapshot(values), {
          offer: payload,
          commission: percent,
          preset_id: !internalOnly && fullFinance ? appliedPreset?.id : null,
          preset_revision:
            !internalOnly && fullFinance ? appliedPreset?.revision : null,
        });
        return courseRecordId.parse(receipt);
      }
      const payload = gross
        ? {
            ...base,
            gross_amount: fixedAdjustedPrice ? total_amount : amount,
            gross_total_amount: total_amount,
            ...sharePayload,
          }
        : {
            ...base,
            amount: fixedAdjustedPrice ? total_amount : amount,
            total_amount,
          };
      const receipt = await draft.write(currentSnapshot(values), {
        offer: payload,
        commission: percent,
        capacity: 1,
        organisation_id: organisation || null,
      });
      return courseRecordId.parse(receipt);
    },
    onSuccess: (jobId, values) => {
      reset(values);
      setDone(true);
      setCreatedId(jobId);
      // The RPC confirmed the saved job. Refresh dependent views in the background.
      void Promise.all([
        client.invalidateQueries({ queryKey: ["jobs"] }),
        client.invalidateQueries({ queryKey: ["job-board"] }),
        client.invalidateQueries({ queryKey: ["job-lifecycle"] }),
        client.invalidateQueries({ queryKey: ["operations"] }),
        client.invalidateQueries({ queryKey: commissionKeys.spend(actor) }),
        client.invalidateQueries({ queryKey: commissionKeys.report(actor) }),
        client.invalidateQueries({ queryKey: commissionKeys.requests(actor) }),
        client.invalidateQueries({
          queryKey: commissionKeys.organisations(actor),
        }),
      ]);
    },
  });
  const canSave =
    online &&
    !staleDraft &&
    !internalOfferBlocked &&
    !Number.isNaN(percent) &&
    !invalidDailyShare &&
    !invalidFixedShare &&
    !presetAdjustmentConflict &&
    !create.isPending &&
    !done;
  const draftConflict =
    courseRun && create.error?.message === "course_run_draft_exists";
  const existingDraft = courseRecordId.safeParse(
    create.error && "details" in create.error
      ? create.error.details
      : undefined,
  );

  // Establish the automatic deadline before the draft bar records its initial
  // snapshot. An untouched form must not look changed as its zone resolves.
  const waitingForDeadlineZone =
    online &&
    !deadlineOverrideZone &&
    ((courseCompanyZone.isFetching && !courseCompanyZone.isFetchedAfterMount) ||
      (!companyZone && profile.isFetching && !profile.isFetchedAfterMount));
  if (
    (restoringTopics && topics.isPending) ||
    pricing.isPending ||
    waitingForDeadlineZone ||
    (!courseRun && organisations.isPending)
  )
    return <Loading />;
  if (
    (restoringTopics && topics.isError) ||
    pricing.isError ||
    (!courseRun && organisations.isError)
  )
    return (
      <ErrorState
        retry={() => {
          if (restoringTopics && topics.isError) void topics.refetch();
          void pricing.refetch();
          if (!courseRun) void organisations.refetch();
        }}
      />
    );

  function stepPanel(panel: OfferStep, children: ReactNode) {
    // Keep every input registered when moving between steps.
    return (
      <section
        className="offer-creation-step"
        id={`${stepId}-${panel}`}
        aria-labelledby={`${stepId}-${panel}-title`}
        hidden={step !== panel}
      >
        <h3
          id={`${stepId}-${panel}-title`}
          ref={(heading) => {
            if (heading) stepHeadings.current[panel] = heading;
          }}
          tabIndex={-1}
        >
          {courseText(panel)}
        </h3>
        {children}
      </section>
    );
  }
  function showInvalidStep(fields: FieldErrors<Values>) {
    goToStep(
      detailsFields.some((field) => fields[field])
        ? "detailsStep"
        : compensationFields.some((field) => fields[field])
          ? "compensationStep"
          : "reviewStep",
    );
  }
  function validateSchedule(sessions: Values["sessions"], zone: string) {
    if (courseRun) return true;
    const checked = checkJobSessions(sessions, zone);
    if ("sessions" in checked) return true;
    const error = { type: "schedule", message: courseText(checked.issue) };
    if ("index" in checked) {
      const part =
        checked.issue === "scheduleStart" || checked.issue === "scheduleFuture"
          ? "starts_at"
          : "ends_at";
      const field = `sessions.${checked.index}.${part}` as const;
      setError(field, error);
      goToStep("detailsStep", () =>
        requestAnimationFrame(() => setFocus(field)),
      );
    } else {
      setError("sessions", error);
      goToStep("detailsStep", () =>
        requestAnimationFrame(() => schedule.current?.focus()),
      );
    }
    return false;
  }
  async function advance() {
    const next = offerSteps[stepIndex + 1];
    if (!next) return;
    if (step === "detailsStep") {
      const valid = await trigger(detailsFields, { shouldFocus: true });
      if (
        !valid ||
        !validateSchedule(getValues("sessions"), getValues("time_zone"))
      )
        return;
    } else {
      const valid = await trigger(compensationFields, { shouldFocus: true });
      if (invalidDailyShare) setShowDailyShareError(true);
      if (
        !valid ||
        internalOfferBlocked ||
        Number.isNaN(percent) ||
        invalidDailyShare ||
        invalidFixedShare ||
        presetAdjustmentConflict
      )
        return;
    }
    goToStep(next);
  }
  function saveOffer(values: Values, forPublication: boolean) {
    // Revalidate at save too: sessions may have passed since Details.
    if (!validateSchedule(values.sessions, values.time_zone)) return;
    setReviewOnSave(forPublication);
    create.mutate({ ...values, publish: false });
  }

  const pricingFields = !internalOnly && (
    <>
      {fullFinance && courseRun?.organisation_id && (
        <>
          <Suspense fallback={null}>
            <TrainingCoursePreset
              actor={actor}
              organisationId={courseRun.organisation_id}
              applied={appliedPreset}
              disabled={create.isPending}
              onApply={(selected) => {
                setAppliedPreset(selected);
                if (!selected) return;
                setDailyShareInput(null);
                setFixedShareInput(null);
                setLecturerDailyInput(null);
                setValue("currency", selected.currency, {
                  shouldDirty: true,
                  shouldValidate: true,
                });
                if (selected.base_rate && selected.rate_unit) {
                  const amount = Number(selected.base_rate);
                  setValue("amount", amount, {
                    shouldDirty: true,
                    shouldValidate: true,
                  });
                  setValue("rate_unit", selected.rate_unit, {
                    shouldDirty: true,
                    shouldValidate: true,
                  });
                  if (selected.rate_unit === "fixed_total")
                    setValue("total_amount", amount, { shouldDirty: true });
                }
              }}
            />
          </Suspense>
          {appliedPreset && watchedCurrency !== appliedPreset.currency && (
            <Notice kind="error">{trainingPriceText("changedCurrency")}</Notice>
          )}
        </>
      )}
      {courseRun?.planningBudget && (
        <p className="muted">
          {courseText("templateBudget", {
            amount: money(
              courseRun.planningBudget.amount,
              courseRun.planningBudget.currency,
              i18n.language,
            ),
            basis: t(courseRun.planningBudget.rate_unit ?? "fixed_total"),
          })}
        </p>
      )}
      <div className="form-row offer-pricing-fields">
        <Field id="job-unit" label={t("unit")}>
          <select
            id="job-unit"
            {...register("rate_unit", {
              onChange: (event) => {
                if (event.target.value === "per_hour")
                  setPricingAdjustments((entries) =>
                    entries.map((entry) => ({ ...entry, units: "" })),
                  );
                if (event.target.value !== "fixed_total")
                  setValue("amount", Number.NaN, { shouldDirty: true });
              },
            })}
          >
            {["fixed_total", "per_day", "per_teaching_unit", "per_hour"].map(
              (unit) => (
                <option key={unit} value={unit}>
                  {t(unit)}
                </option>
              ),
            )}
          </select>
        </Field>
        <Field id="job-currency" label={t("currency")}>
          <select id="job-currency" {...register("currency")}>
            {currencyCodes.map((code) => (
              <option key={code} value={code}>
                {code}
              </option>
            ))}
          </select>
        </Field>
        {showUnitRate && (
          <Field
            id="job-amount"
            label={gross ? priceText("grossRate") : t("amount")}
            error={Boolean(errors.amount)}
            hint={errors.amount ? courseText("validCompensation") : undefined}
          >
            <input
              id="job-amount"
              type="number"
              min="0"
              max="1000000"
              step="0.01"
              {...register("amount", {
                valueAsNumber: true,
              })}
            />
          </Field>
        )}
        {!showUnitRate && (
          <Field
            id="job-total"
            label={gross ? priceText("grossTotal") : t("total")}
            error={Boolean(errors.total_amount)}
            hint={
              errors.total_amount ? courseText("validCompensation") : undefined
            }
          >
            <input
              id="job-total"
              type="number"
              min="0"
              max="1000000"
              step="0.01"
              {...register("total_amount", { valueAsNumber: true })}
            />
          </Field>
        )}
        {canSetShare && (dailyShareAvailable || usesFixedRule) && (
          <CourseShareModeField
            id="job-course-share-mode"
            daily={usesDailyShare}
            fixed={usesFixedShare}
            onFixed={(fixed) => {
              setLecturerDailyInput(null);
              setFixedShareInput(fixed ? "" : null);
            }}
            enableDaily={dailyShareAvailable}
            onChange={(daily) => {
              setDailyShareInput(daily ? "" : null);
              setShowDailyShareError(false);
            }}
          />
        )}
        {usesFixedShare && (
          <Field
            id="job-course-fixed-share"
            label={priceText("courseShareFixedAmount", {
              currency: watchedCurrency,
            })}
            error={invalidFixedShare && fixedShareInput !== ""}
            hint={priceText("courseShareFixedHint")}
          >
            <input
              id="job-course-fixed-share"
              type="number"
              min="0"
              max={Number.isFinite(watchedTotal) ? watchedTotal : 1000000}
              step="0.01"
              value={
                Number.isFinite(fixedAmount)
                  ? fixedAmount
                  : (fixedShareInput ?? "")
              }
              onChange={(event) => {
                setLecturerDailyInput(null);
                setFixedShareInput(event.target.value);
              }}
            />
          </Field>
        )}
        {usesFixedShare && (
          <Field
            id="job-course-fixed-lecturer"
            label={priceText("courseShareFixedLecturer")}
          >
            <input
              id="job-course-fixed-lecturer"
              type="number"
              min="0"
              max={Number.isFinite(watchedTotal) ? watchedTotal : 1000000}
              step="0.01"
              value={fixedSplit?.lecturer ?? ""}
              disabled={!dailyShareAvailable || !(watchedTotal > 0)}
              onChange={(event) => {
                const raw = event.currentTarget.value;
                const cents = Math.round(
                  event.currentTarget.valueAsNumber * 100,
                );
                const limit = Math.round(watchedTotal * 100);
                setLecturerDailyInput(null);
                if (!raw) setFixedShareInput("");
                else if (cents >= 0 && cents <= limit)
                  setFixedShareInput(((limit - cents) / 100).toFixed(2));
              }}
            />
          </Field>
        )}
        {usesFixedShare && (
          <Field
            id="job-course-daily-lecturer"
            label={courseText("lecturerPerDay")}
            error={lecturerDailyInput !== null && invalidFixedShare}
            hint={
              lecturerDailyInput !== null && invalidFixedShare
                ? i18n.language.startsWith("de")
                  ? "Gib einen gültigen Betrag ein, dessen Gesamtwert den Auftragspreis nicht übersteigt."
                  : "Enter a valid amount whose total does not exceed the customer price."
                : courseText("lecturerPerDayHint")
            }
          >
            <input
              id="job-course-daily-lecturer"
              type="number"
              min="0"
              step="0.01"
              disabled={
                !dailyShareAvailable || !teachingDays || !(watchedTotal > 0)
              }
              value={
                lecturerDailyInput ??
                (fixedSplit &&
                teachingDays &&
                Math.round(fixedSplit.lecturer * 100) % teachingDays === 0
                  ? fixedSplit.lecturer / teachingDays
                  : "")
              }
              onChange={(event) =>
                setLecturerDailyInput(event.currentTarget.value)
              }
            />
          </Field>
        )}
        {usesDailyShare && (
          <Field
            id="job-course-daily-share"
            label={priceText("courseShareDailyAmount", {
              currency: watchedCurrency,
            })}
            error={showDailyShareError && invalidDailyShare}
            hint={
              showDailyShareError && invalidDailyShare
                ? priceText(
                    !dailyShareAvailable
                      ? "courseShareDailyUnavailable"
                      : !Number.isFinite(dailyShareAmount)
                        ? "courseShareDailyInvalid"
                        : !teachingDays
                          ? "courseShareDailyMissingDays"
                          : !schema.shape.total_amount.safeParse(watchedTotal)
                                .success
                            ? "courseShareDailyMissingTotal"
                            : "courseShareDailyExceeds",
                  )
                : priceText("courseShareDailyHint")
            }
          >
            <input
              id="job-course-daily-share"
              type="number"
              min="0"
              max="1000000"
              step="0.01"
              value={dailyShareInput ?? ""}
              onChange={(event) => setDailyShareInput(event.target.value)}
            />
          </Field>
        )}
        {canSetShare && !usesFixedRule && (
          <CourseCommissionField
            id="job-course-commission"
            value={commission}
            onChange={(value) => {
              setCommission(value);
              if (!courseRun) setDone(false);
            }}
            netWhenBlank={!fullFinance}
            defaultShare={defaultOfferShare}
            disabled={create.isPending}
          />
        )}
        {canSetShare && !usesFixedRule && (
          <Field
            id="job-lecturer-percent"
            label={courseText("lecturerPercent")}
          >
            <input
              id="job-lecturer-percent"
              type="number"
              min="0"
              max="100"
              step="0.01"
              value={
                commission !== "" && Number.isFinite(Number(commission))
                  ? Number((100 - Number(commission)).toFixed(2))
                  : ""
              }
              onChange={(event) => {
                const raw = event.currentTarget.value;
                const value = event.currentTarget.valueAsNumber;
                if (!raw) setCommission("");
                else if (value >= 0 && value <= 100)
                  setCommission((100 - value).toFixed(2));
                if (!courseRun) setDone(false);
              }}
            />
          </Field>
        )}
      </div>
      {presetAdjustmentConflict && (
        <Notice kind="error">
          {i18n.language.startsWith("de")
            ? "Entferne die Preisvorlage oder die Angaben zu Unterrichtseinheiten und Pausen. Die Vorlage kann eigene Vergütungsregeln enthalten."
            : "Remove the pricing preset or the teaching-unit and break entries. The preset may contain its own compensation rules."}
          <Button
            type="button"
            variant="secondary"
            onClick={() => {
              setPricingAdjustments([]);
              setMaxUnitsPerDay("");
            }}
          >
            {i18n.language.startsWith("de")
              ? "Einheiten und Pausen entfernen"
              : "Clear units and breaks"}
          </Button>
        </Notice>
      )}
      {showUnitRate && rateUnit !== "per_day" && pricingSessions && (
        <fieldset>
          <legend>
            {i18n.language.startsWith("de")
              ? "Unterricht und Pausen je Termin"
              : "Teaching and breaks per session"}
          </legend>
          <p className="muted">
            {i18n.language.startsWith("de")
              ? "Leer lassen für die Berechnung nach Termindauer. Bei Eingaben wird der berechnete Preis als Gesamtpreis gespeichert; die Angaben zu Einheiten und Pausen werden in den Bedingungen gespeichert. Eingetragene Unterrichtseinheiten ersetzen die Berechnung nach Dauer und gelten bereits nach Pausenabzug. Pausenfenster beziehen sich auf die Zeitzone des Termins und können nicht zusammen mit manuellen Unterrichtseinheiten oder Pausenminuten verwendet werden."
              : "Leave blank to calculate from the session duration. When entered, the calculated price is saved as a fixed total; unit and break details are saved in the terms. Entered teaching units replace the duration calculation and already exclude breaks. Break windows use the session time zone and cannot be combined with manually entered units or break minutes."}
          </p>
          {rateUnit === "per_teaching_unit" && (
            <Field
              id="max-units-per-day"
              label={
                i18n.language.startsWith("de")
                  ? "Maximale Unterrichtseinheiten pro Tag (optional)"
                  : "Maximum teaching units per day (optional)"
              }
              hint={
                i18n.language.startsWith("de")
                  ? "Höchstens 32 UE pro Tag; die Vorschau berücksichtigt diese Grenze."
                  : "Up to 32 units per day; the preview applies this limit."
              }
            >
              <input
                id="max-units-per-day"
                type="number"
                min="0.01"
                max="32"
                step="0.01"
                value={maxUnitsPerDay}
                onChange={(event) => setMaxUnitsPerDay(event.target.value)}
              />
            </Field>
          )}
          {pricingSessions.length > 1 && (
            <Button
              type="button"
              variant="secondary"
              disabled={
                !pricingAdjustments[0]?.units &&
                !pricingAdjustments[0]?.breakMinutes &&
                !pricingAdjustments[0]?.breaks?.length
              }
              onClick={() =>
                setPricingAdjustments(
                  pricingSessions.map(() => ({ ...pricingAdjustments[0] })),
                )
              }
            >
              {i18n.language.startsWith("de")
                ? "Angaben des ersten Termins für alle übernehmen"
                : "Apply the first session’s values to all sessions"}
            </Button>
          )}
          {pricingSessions.map((session, index) => (
            <div
              className="form-row offer-session-price"
              key={`${session.starts_at}-${index}`}
            >
              <strong>
                {dateTimeRange(
                  session.starts_at,
                  session.ends_at,
                  i18n.language,
                  valuesTimeZone,
                )}
              </strong>
              {rateUnit === "per_teaching_unit" && (
                <Field
                  id={`pricing-units-${index}`}
                  label={
                    i18n.language.startsWith("de")
                      ? `Unterrichtseinheiten · Termin ${index + 1}`
                      : `Teaching units · Session ${index + 1}`
                  }
                >
                  <input
                    id={`pricing-units-${index}`}
                    type="number"
                    min="0.01"
                    step="0.01"
                    value={pricingAdjustments[index]?.units ?? ""}
                    onChange={(event) =>
                      setPricingAdjustments((old) => {
                        const next = [...old];
                        next[index] = {
                          ...old[index],
                          units: event.target.value,
                          breakMinutes: old[index]?.breakMinutes ?? "",
                        };
                        return next;
                      })
                    }
                  />
                </Field>
              )}
              <Field
                id={`pricing-break-${index}`}
                label={
                  i18n.language.startsWith("de")
                    ? `Pause in Minuten · Termin ${index + 1}`
                    : `Break in minutes · Session ${index + 1}`
                }
              >
                <input
                  id={`pricing-break-${index}`}
                  type="number"
                  min="0"
                  step="1"
                  value={pricingAdjustments[index]?.breakMinutes ?? ""}
                  onChange={(event) =>
                    setPricingAdjustments((old) => {
                      const next = [...old];
                      next[index] = {
                        ...old[index],
                        units: old[index]?.units ?? "",
                        breakMinutes: event.target.value,
                      };
                      return next;
                    })
                  }
                />
              </Field>
              {(pricingAdjustments[index]?.breaks ?? []).map(
                (pause, pauseIndex) => (
                  <div className="form-row" key={pauseIndex}>
                    {(["start", "end"] as const).map((part) => (
                      <Field
                        key={part}
                        id={`pricing-break-${index}-${pauseIndex}-${part}`}
                        label={`${i18n.language.startsWith("de") ? (part === "start" ? "Pausenbeginn" : "Pausenende") : part === "start" ? "Break start" : "Break end"} · ${index + 1}.${pauseIndex + 1}`}
                      >
                        <input
                          id={`pricing-break-${index}-${pauseIndex}-${part}`}
                          type="time"
                          value={pause[part]}
                          onChange={(event) => {
                            const value = event.currentTarget.value;
                            setPricingAdjustments((old) => {
                              const next = [...old];
                              const entry = old[index] ?? {
                                units: "",
                                breakMinutes: "",
                              };
                              const breaks = [...(entry.breaks ?? [])];
                              breaks[pauseIndex] = {
                                ...breaks[pauseIndex],
                                [part]: value,
                              };
                              next[index] = { ...entry, breaks };
                              return next;
                            });
                          }}
                        />
                      </Field>
                    ))}
                    <Button
                      type="button"
                      variant="ghost"
                      onClick={() =>
                        setPricingAdjustments((old) => {
                          const next = [...old];
                          const entry = old[index];
                          next[index] = {
                            ...entry,
                            breaks: (entry.breaks ?? []).filter(
                              (_, i) => i !== pauseIndex,
                            ),
                          };
                          return next;
                        })
                      }
                    >
                      {i18n.language.startsWith("de")
                        ? `Pause ${index + 1}.${pauseIndex + 1} entfernen`
                        : `Remove break ${index + 1}.${pauseIndex + 1}`}
                    </Button>
                  </div>
                ),
              )}
              <Button
                type="button"
                variant="secondary"
                disabled={
                  (pricingAdjustments[index]?.breaks?.length ?? 0) >= 12
                }
                onClick={() =>
                  setPricingAdjustments((old) => {
                    const next = [...old];
                    const entry = old[index] ?? { units: "", breakMinutes: "" };
                    next[index] = {
                      ...entry,
                      breaks: [...(entry.breaks ?? []), { start: "", end: "" }],
                    };
                    return next;
                  })
                }
              >
                {i18n.language.startsWith("de")
                  ? `Pausenfenster hinzufügen · Termin ${index + 1}`
                  : `Add break window · Session ${index + 1}`}
              </Button>
            </div>
          ))}
          {hasAdjustments && !scheduledPrice && (
            <Notice kind="error">
              {i18n.language.startsWith("de")
                ? "Prüfe die Pausen: Zeitfenster müssen vollständig, innerhalb des Termins und überschneidungsfrei sein. Für Zeitfenster und das Tageslimit müssen Termine innerhalb eines Kalendertags liegen. Zeitfenster sind nicht zusammen mit Pausenminuten oder manuell eingegebenen UE möglich. Die UE-Grenze muss zwischen 0,01 und 32 liegen."
                : "Check breaks: windows must be complete, within the session and non-overlapping. Windows and daily limits require sessions within one calendar day. Windows cannot be combined with break minutes or manually entered teaching units. The unit limit must be between 0.01 and 32."}
            </Notice>
          )}
        </fieldset>
      )}
      {showUnitRate && (
        <p className="muted" aria-live="polite">
          {scheduledPrice &&
          schema.shape.total_amount.safeParse(scheduledPrice.total).success
            ? courseText("calculatedPrice", {
                amount: money(
                  scheduledPrice.total,
                  watchedCurrency,
                  i18n.language,
                ),
                rate: money(watchedRate, watchedCurrency, i18n.language),
                quantity: scheduledPrice.quantity.toLocaleString(
                  i18n.language,
                  { maximumFractionDigits: 4 },
                ),
                basis: courseText(`quantity_${rateUnit}`, {
                  count: scheduledPrice.quantity,
                  minutes: presetUnitMinutes,
                }),
              })
            : errors.total_amount &&
                Number.isFinite(watchedRate) &&
                !errors.amount
              ? courseText(
                  scheduledPrice
                    ? "validCompensation"
                    : rateUnit === "per_teaching_unit" &&
                        presetUnitMinutes === null
                      ? "missingPricingPreset"
                      : "missingPricingSchedule",
                )
              : courseText("scheduledPriceHint")}
        </p>
      )}
      {dailySplit && (
        <p className="muted" aria-live="polite">
          {priceText("courseShareDailyCalculation", {
            amount: money(dailyShareAmount, watchedCurrency, i18n.language),
            count: teachingDays ?? 0,
            total: money(dailySplit.platform, watchedCurrency, i18n.language),
          })}
        </p>
      )}
      {gross && (!usesFixedRule || dailySplit || fixedSplit) && (
        <>
          <RoleFeePreview
            gross={Number(watchedTotal)}
            grossRate={showUnitRate ? watchedRate : undefined}
            access={pricing.data}
            currency={watchedCurrency}
            platformPercent={percent}
            fixedSplit={fixedSplit ?? dailySplit ?? undefined}
          />
          <p className="muted commercial-small">
            {priceText("splitHint")} {priceText("feeBasis")}
          </p>
        </>
      )}
    </>
  );
  return (
    <form
      className={`admin-form offer-editor offer-editor-guided ${courseRun?.returnToCourse ? "offer-editor-in-dialog" : "panel"}`}
      noValidate
      onSubmit={(event) => {
        if (step !== "reviewStep") {
          event.preventDefault();
          if (!create.isPending && !done) void advance();
          return;
        }
        if (!canSave) {
          event.preventDefault();
          return;
        }
        void handleSubmit(
          (values) => saveOffer(values, false),
          showInvalidStep,
        )(event);
      }}
    >
      <h2 className={courseRun?.returnToCourse ? "sr-only" : undefined}>
        {courseRun ? courseText("fromCourse") : t("createJob")}
      </h2>
      {staleDraft && (
        <Notice kind="error">
          {courseText("sourceChanged")}{" "}
          <Button
            type="button"
            variant="secondary"
            onClick={() => setReviewedSource(courseRun!.source_revision)}
          >
            {draftText("acceptCourseRevision")}
          </Button>
        </Notice>
      )}
      {courseRun && (
        <div className="offer-creation-source">
          <h3>{courseRun.title}</h3>
          <p>
            {[
              courseRun.customer_name,
              t(courseRun.delivery_type),
              courseRun.location,
              courseRun.time_zone,
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
      )}
      <nav
        className="offer-creation-nav"
        aria-label={courseText("creationSteps")}
      >
        <ol>
          {offerSteps.map((item, index) => (
            <li key={item}>
              <Button
                type="button"
                variant={step === item ? "secondary" : "ghost"}
                aria-current={step === item ? "step" : undefined}
                aria-controls={`${stepId}-${item}`}
                disabled={create.isPending || done || index > stepIndex}
                onClick={() => goToStep(item)}
              >
                <span aria-hidden="true">{index + 1}</span> {courseText(item)}
              </Button>
            </li>
          ))}
        </ol>
      </nav>
      <fieldset className="contents" disabled={create.isPending || done}>
        {stepPanel(
          "detailsStep",
          <>
            {!courseRun && (
              <>
                <Field
                  id="job-organisation"
                  label={courseText("company")}
                  hint={courseText("companyAssignment")}
                >
                  <select
                    id="job-organisation"
                    {...register("organisation", {
                      onChange: (event) => {
                        const selected = organisations.data?.find(
                          (org) => org.id === event.target.value,
                        );
                        setValue("customer_name", selected?.name ?? "", {
                          shouldDirty: true,
                          shouldValidate: true,
                        });
                      },
                    })}
                  >
                    <option value="">{priceText("newCustomer")}</option>
                    {organisations.data
                      ?.filter((org) => !org.archived_at)
                      .map((org) => (
                        <option key={org.id} value={org.id}>
                          {org.name}
                        </option>
                      ))}
                  </select>
                </Field>
                <div className="form-row">
                  <Field
                    id="job-title"
                    label={courseText("listingTitle")}
                    error={Boolean(errors.title)}
                  >
                    <input id="job-title" {...register("title")} />
                  </Field>
                  <Field
                    id="job-customer"
                    label={t("customer")}
                    error={Boolean(errors.customer_name)}
                  >
                    <input
                      id="job-customer"
                      {...register("customer_name")}
                      readOnly={Boolean(selectedOrganisation)}
                    />
                  </Field>
                </div>
                <Field
                  id="job-description"
                  label={t("description")}
                  error={Boolean(errors.description)}
                >
                  <textarea
                    id="job-description"
                    rows={4}
                    {...register("description")}
                  />
                </Field>
                <div className="form-row">
                  <Field id="job-delivery" label={t("delivery")}>
                    <select id="job-delivery" {...register("delivery_type")}>
                      <option value="online">{t("online")}</option>
                      <option value="onsite">{t("onsite")}</option>
                    </select>
                  </Field>
                  <Field
                    id="job-location"
                    label={
                      i18n.language.startsWith("de")
                        ? "Ort / Link"
                        : "Location / link"
                    }
                  >
                    <input id="job-location" {...register("location")} />
                  </Field>
                  <Field
                    id="job-zone"
                    label={t("timezone")}
                    error={Boolean(errors.time_zone)}
                  >
                    <input id="job-zone" {...register("time_zone")} />
                  </Field>
                </div>
                <fieldset
                  className="offer-creation-group offer-creation-schedule"
                  ref={schedule}
                  tabIndex={-1}
                  aria-describedby={
                    errors.sessions?.message ? scheduleErrorId : undefined
                  }
                >
                  <legend>{t("sessions")}</legend>
                  {errors.sessions?.message && (
                    <div id={scheduleErrorId}>
                      <Notice kind="error">{errors.sessions.message}</Notice>
                    </div>
                  )}

                  <SessionScroll label={t("sessions")}>
                    {fields.map((field, index) => (
                      <div className="session-form-row" key={field.id}>
                        <Field
                          id={`session-start-${index}`}
                          label={`${t("start")} ${index + 1}`}
                          error={sessionFieldError(
                            errors.sessions?.[index]?.starts_at,
                          )}
                        >
                          <input
                            id={`session-start-${index}`}
                            type="datetime-local"
                            {...register(`sessions.${index}.starts_at`)}
                          />
                        </Field>
                        <Field
                          id={`session-end-${index}`}
                          label={`${t("end")} ${index + 1}`}
                          error={sessionFieldError(
                            errors.sessions?.[index]?.ends_at,
                          )}
                        >
                          <input
                            id={`session-end-${index}`}
                            type="datetime-local"
                            {...register(`sessions.${index}.ends_at`)}
                          />
                        </Field>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon"
                          disabled={fields.length < 2}
                          aria-label={`${t("remove")} ${index + 1}`}
                          onClick={() => {
                            remove(index);
                            setPricingAdjustments((old) =>
                              Array.from(
                                old,
                                (entry) =>
                                  entry ?? { units: "", breakMinutes: "" },
                              ).filter((_, position) => position !== index),
                            );
                            const next = Math.min(index, fields.length - 2);
                            requestAnimationFrame(() =>
                              setFocus(`sessions.${next}.starts_at`),
                            );
                          }}
                        >
                          <Trash2 size={18} aria-hidden="true" />
                        </Button>
                      </div>
                    ))}
                  </SessionScroll>
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={fields.length >= 60}
                    onClick={() => append({ starts_at: "", ends_at: "" })}
                  >
                    <Plus size={17} />
                    {t("newSession")}
                  </Button>
                </fieldset>
              </>
            )}
            {courseRun && (
              <>
                <p className="muted">{courseText("guidedSourceHelp")}</p>
                <section className="course-offer-schedule">
                  <header className="course-offer-schedule-header">
                    <h3>{courseText("schedule")}</h3>
                    <Button asChild variant="secondary">
                      <Link to={`/courses?run=${courseRun.course_run_id}`}>
                        {courseText("plan")}
                      </Link>
                    </Button>
                  </header>
                  <SessionScroll label={courseText("schedule")}>
                    <ol className="session-list">
                      {courseRun.sessions.map((row) => (
                        <li key={row.source_course_session_id}>
                          <div>
                            <strong>
                              {dateTimeRange(
                                row.starts_at,
                                row.ends_at,
                                i18n.language,
                                courseRun.time_zone,
                              )}
                            </strong>
                          </div>
                        </li>
                      ))}
                    </ol>
                  </SessionScroll>
                </section>
                <BuildingBlockReference templateId={courseRun.template_id} />
              </>
            )}
            {courseRun && (
              <fieldset className="offer-creation-group">
                <legend>{courseText("listingHeading")}</legend>
                <Field
                  id="job-title"
                  label={courseText("listingTitle")}
                  error={Boolean(errors.title)}
                >
                  <input
                    id="job-title"
                    maxLength={200}
                    {...register("title")}
                  />
                </Field>
                <Field
                  id="job-description"
                  label={courseText("listingDescription")}
                  error={Boolean(errors.description)}
                >
                  <textarea
                    id="job-description"
                    rows={5}
                    maxLength={12000}
                    {...register("description")}
                  />
                </Field>
              </fieldset>
            )}
            <Field
              id="job-terms"
              label={courseRun ? courseText("optionalTerms") : t("terms")}
              error={Boolean(errors.terms)}
              hint={courseRun ? undefined : t("totalHint")}
            >
              <textarea id="job-terms" rows={4} {...register("terms")} />
            </Field>
            {!courseRun && (
              <details
                className="offer-topic-picker"
                onToggle={(event) => {
                  if (event.currentTarget.open) setOpenedTopics(true);
                }}
              >
                <summary>
                  {t("requirements")} ({selectedTopicIds.length})
                </summary>
                {openedTopics && topics.isPending && <Loading />}
                {openedTopics && topics.isError && (
                  <ErrorState retry={() => void topics.refetch()} />
                )}
                <div className="offer-topic-options">
                  {selectableTopics(topics.data ?? [], selectedTopicIds).map(
                    (topic) => (
                      <label key={topic.id} className="checkbox-label">
                        <input
                          type="checkbox"
                          value={topic.id}
                          {...register("topic_ids")}
                        />
                        {i18n.language.startsWith("de")
                          ? topic.label_de
                          : topic.label_en}
                        {topic.archived_at &&
                          ` (${i18n.getFixedT(i18n.language, "taxonomy")("archived")})`}
                      </label>
                    ),
                  )}
                </div>
              </details>
            )}
          </>,
        )}
        {stepPanel(
          "compensationStep",
          <>
            {(hasCompanyRoster || internalOfferBlocked) && (
              <fieldset className="offer-creation-group offer-setup">
                <legend>{courseText("offerSetup")}</legend>
                {hasCompanyRoster && (
                  <div className="offer-audience">
                    <label className="checkbox-label">
                      <input
                        type="checkbox"
                        checked={internalOnly}
                        disabled={
                          courseRun?.company_only_course || create.isPending
                        }
                        aria-describedby="offer-audience-hint"
                        onChange={(event) =>
                          setInternalPreference(event.target.checked)
                        }
                      />
                      {courseText("companyOnly")}
                    </label>
                    <p id="offer-audience-hint" className="muted">
                      {courseText(
                        courseRun?.company_only_course
                          ? "companyAudiencePreconfigured"
                          : "companyAudienceHelp",
                      )}
                    </p>
                    {internalOnly && <p>{priceText("internalStaffing")}</p>}
                  </div>
                )}
                {internalOfferBlocked && (
                  <Notice kind="error">
                    {courseText("companyRosterNeeded")}
                  </Notice>
                )}
              </fieldset>
            )}
            {pricingFields &&
              (courseRun ? (
                <fieldset className="offer-creation-group">
                  <legend>
                    {courseText(gross ? "grossPricing" : "lecturerPricing")}
                  </legend>
                  <p className="muted">
                    {courseText(
                      gross ? "grossPricingHint" : "lecturerPricingHint",
                    )}
                  </p>
                  {pricingFields}
                </fieldset>
              ) : (
                pricingFields
              ))}
          </>,
        )}
        {stepPanel(
          "reviewStep",
          <>
            {step === "reviewStep" && (
              <dl className="offer-creation-review">
                <div>
                  <dt>{courseText("listingTitle")}</dt>
                  <dd>{getValues("title") || "—"}</dd>
                </div>
                <div>
                  <dt>{courseText("schedule")}</dt>
                  <dd>
                    {courseText("scheduledCount", {
                      count: courseRun?.sessions.length ?? sessionInputs.length,
                    })}
                  </dd>
                </div>
                <div>
                  <dt>{courseText("reviewAudience")}</dt>
                  <dd>
                    {courseText(
                      internalOnly ? "reviewCompany" : "reviewMarketplace",
                    )}
                  </dd>
                </div>
                <div>
                  <dt>{courseText("reviewBilling")}</dt>
                  <dd>
                    {internalOnly
                      ? courseText("reviewNoBilling")
                      : Number.isFinite(watchedTotal)
                        ? `${gross ? priceText("grossTotal") : courseText("lecturerPricing")} · ${money(watchedTotal, watchedCurrency, i18n.language)}`
                        : "—"}
                  </dd>
                </div>
                {dailySplit && (
                  <>
                    <div>
                      <dt>{priceText("platformShare")}</dt>
                      <dd>
                        {money(
                          dailySplit.platform,
                          watchedCurrency,
                          i18n.language,
                        )}
                      </dd>
                    </div>
                    <div>
                      <dt>{priceText("lecturerShare")}</dt>
                      <dd>
                        {money(
                          dailySplit.lecturer,
                          watchedCurrency,
                          i18n.language,
                        )}
                      </dd>
                    </div>
                  </>
                )}
              </dl>
            )}
            <Field
              id="job-claim-deadline"
              label={lifeText("deadline")}
              hint={courseText("claimDeadlineHelp", { zone: deadlineZone })}
              error={Boolean(errors.claim_deadline)}
            >
              <input
                id="job-claim-deadline"
                type="datetime-local"
                {...register("claim_deadline", {
                  onChange: () => setDeadlineOverrideZone(deadlineZone),
                })}
              />
            </Field>
          </>,
        )}
      </fieldset>
      {!done && (
        <div className="form-actions offer-creation-navigation">
          {stepIndex > 0 && (
            <Button
              type="button"
              variant="secondary"
              disabled={create.isPending}
              onClick={() => goToStep(offerSteps[stepIndex - 1]!)}
            >
              {draftText("previousStep")}
            </Button>
          )}
          {step === "reviewStep" ? (
            <>
              <Button type="submit" variant="secondary" disabled={!canSave}>
                {courseText("saveOfferDraft")}
              </Button>
              <Button
                type="button"
                disabled={!canSave}
                onClick={(event) => {
                  void handleSubmit(
                    (values) => saveOffer(values, true),
                    showInvalidStep,
                  )(event);
                }}
              >
                {courseText("reviewPublication")}
              </Button>
            </>
          ) : (
            <Button
              type="button"
              disabled={create.isPending}
              onClick={() => void advance()}
            >
              {draftText("nextStep")}
            </Button>
          )}
        </div>
      )}
      {!done && (
        <DraftSaveBar
          snapshot={currentSnapshot()}
          saver={draft}
          busy={create.isPending}
          onReload={draft.reload}
          onPendingChange={draft.onPendingChange}
        />
      )}
      {Object.keys(errors).length > 0 && (
        <Notice kind="error">{t("invalidForm")}</Notice>
      )}
      {draftConflict && (
        <Notice kind="error">
          {courseText("draftExists")}{" "}
          <Link
            to={
              existingDraft.success
                ? `/jobs/${existingDraft.data}`
                : `/courses?run=${courseRun.course_run_id}`
            }
          >
            {courseText(existingDraft.success ? "openOfferDraft" : "plan")}
          </Link>
        </Notice>
      )}
      {create.isError && !draftConflict && (
        <Notice kind="error">
          {courseRun && create.error.message === "course_run_source_changed"
            ? courseText("sourceChanged")
            : courseRun &&
                create.error.message === "course_run_customer_required"
              ? courseText("customerRequired")
              : create.error.message === "course_offer_roster_required"
                ? courseText("companyRosterNeeded")
                : create.error.message === "company_offer_content_required"
                  ? courseText("companyOfferContentRequired")
                  : create.error.message === "invalid_deadline"
                    ? courseText("claimDeadlineInvalid")
                    : t(invalidTime ? "invalidTime" : "error")}
        </Notice>
      )}
      {done && (
        <Notice>
          {courseText(
            publishedDraft
              ? internalOnly
                ? "publishedCompanyOffer"
                : "publishedOffer"
              : "savedOfferDraft",
          )}
        </Notice>
      )}
      {createdId && (
        <div className="form-actions">
          {!publishedDraft && (
            <PublishOfferDraft
              jobId={createdId}
              reviewOnMount={reviewOnSave}
              standalone={!courseRun}
              onPublished={() => setPublishedDraft(true)}
            />
          )}
          {done && courseRun && publishedDraft && (
            <Button type="button" variant="secondary" onClick={draft.start}>
              {courseText("addAnother")}
            </Button>
          )}
          {!courseRun && (
            <Button type="button" variant="secondary" onClick={draft.start}>
              {draftText("newOfferDraft")}
            </Button>
          )}
          <Button asChild variant="secondary">
            <Link
              to={
                courseRun?.returnToCourse
                  ? `/courses?run=${courseRun.course_run_id}`
                  : `/jobs/${createdId}`
              }
            >
              {courseText(
                courseRun?.returnToCourse
                  ? "returnToCourse"
                  : !publishedDraft
                    ? "openOfferDraft"
                    : "openJob",
              )}
            </Link>
          </Button>
          <Button asChild variant="secondary">
            <Link to={`/jobs/${createdId}#job-briefing`}>
              {briefingText("configureLink")}
            </Link>
          </Button>
          <Button asChild variant="secondary">
            <Link to={`/jobs/${createdId}#job-documents`}>
              {lifeText("manageAttachments")}
            </Link>
          </Button>
        </div>
      )}
    </form>
  );
}

/** Author a course-backed offer from either the course workspace or administration. */
export function CourseOfferForm({
  runId,
  returnToCourse = false,
  startAtCompensation = false,
  onDraftPendingChange,
}: {
  runId: string;
  returnToCourse?: boolean;
  startAtCompensation?: boolean;
  onDraftPendingChange?: (pending: boolean) => void;
}) {
  const { t } = useTranslation();
  const courseText = useTranslation("courseOffer").t;
  const { session } = useAuth();
  const actor = session!.user.id;
  const permissions = useQuery(permissionsQuery(actor));
  const allowed =
    permissions.data?.includes("jobs.manage") &&
    permissions.data.includes("courses.manage");
  const course = useQuery({
    ...courseRunJobDefaultsQuery(actor, runId),
    enabled: Boolean(runId && allowed),
  });
  const pricing = useQuery({
    ...commissionAccessQuery(actor),
    enabled: Boolean(allowed),
  });
  const canSeedBudget =
    pricing.data?.can_manage_gross ||
    pricing.data?.can_manage_own_course_pricing;
  const budget = useQuery(
    templatePlanningBudgetQuery(
      actor,
      canSeedBudget ? course.data?.template_id : undefined,
    ),
  );
  if (permissions.isError)
    return <ErrorState retry={() => void permissions.refetch()} />;
  if (permissions.isPending) return <Loading />;
  if (!allowed) return <Notice kind="error">{t("noAccess")}</Notice>;
  if (course.isPending) return <Loading />;
  if (course.isError) return <ErrorState retry={() => void course.refetch()} />;
  if (!course.data.organisation_id)
    return (
      <>
        <Notice kind="error">{courseText("customerRequired")}</Notice>
        <Button asChild variant="secondary">
          <Link to={`/courses?run=${runId}`}>{courseText("plan")}</Link>
        </Button>
      </>
    );
  if (pricing.isPending || (canSeedBudget && budget.isPending))
    return <Loading />;
  if (budget.isError) return <ErrorState retry={() => void budget.refetch()} />;
  return (
    <OfferEditor
      actor={actor}
      onDraftPendingChange={onDraftPendingChange}
      course={{
        ...course.data,
        planningBudget: budget.data ?? undefined,
        returnToCourse,
        startAtCompensation,
      }}
    />
  );
}

/** The live draft editor is shared by both offer entry points. */
function OfferEditor({
  actor,
  course,
  onDraftPendingChange,
}: {
  actor: string;
  course?: CourseOfferSource;
  onDraftPendingChange?: (pending: boolean) => void;
}) {
  return (
    <Suspense fallback={<Loading />}>
      <OfferCreatorDrafts
        key={course?.course_run_id ?? "standalone"}
        actor={actor}
        course={course?.course_run_id ?? null}
        Form={JobForm}
        courseRun={course}
        onDraftPendingChange={onDraftPendingChange}
      />
    </Suspense>
  );
}

/** Choose a standalone draft or server-loaded course source from the route and current capabilities. */
export function AdminPage() {
  const { t, i18n } = useTranslation();
  const { session } = useAuth();
  const permissions = useQuery(permissionsQuery(session!.user.id));
  const [params] = useSearchParams();
  const runId = params.get("courseRun") ?? "";
  const canImport =
    __PORTAL_INTERNAL_EDITION__ &&
    permissions.isSuccess &&
    permissions.data.includes("jobs.manage") &&
    permissions.data.includes("courses.manage");
  const [draftPending, setDraftPending] = useState(false);
  const { blocker } = useDraftNavigation(draftPending);
  if (permissions.isPending) return <Loading />;
  if (permissions.isError)
    return <ErrorState retry={() => void permissions.refetch()} />;
  if (!permissions.data.includes("jobs.manage"))
    return (
      <>
        <PageHeading title={t("admin")} />
        <Notice kind="error">{t("noAccess")}</Notice>
      </>
    );
  const de = i18n.language.startsWith("de");
  const creating = Boolean(runId || params.get("create") === "job");
  return (
    <>
      <PageHeading
        title={
          de ? "Kurse & Aufträge verwalten" : "Manage courses & assignments"
        }
        description={
          de
            ? "Kursdurchführungen planen, Unternehmen zuordnen und vollständige Lehrblöcke vergeben."
            : "Plan course runs, link customers and allocate complete teaching blocks."
        }
      />
      {creating ? (
        <div className="section-stack">
          <div className="page-actions">
            <Button asChild variant="ghost">
              <Link to="/admin/assignments">
                {de ? "Zur Auftragsübersicht" : "Back to assignment overview"}
              </Link>
            </Button>
          </div>
          {runId ? (
            <CourseOfferForm
              runId={runId}
              onDraftPendingChange={setDraftPending}
            />
          ) : (
            <OfferEditor
              actor={session!.user.id}
              onDraftPendingChange={setDraftPending}
            />
          )}
          {blocker.state === "blocked" && (
            <CourseDraftCloseDialog
              open
              pending={draftPending}
              offer
              onResume={blocker.reset}
              onClose={blocker.proceed}
            />
          )}
        </div>
      ) : params.get("view") === "training-import" ? (
        canImport ? (
          <Suspense fallback={<Loading />}>
            <TrainingBlockImportPanel actor={session!.user.id} />
          </Suspense>
        ) : (
          <Notice kind="error">{t("noAccess")}</Notice>
        )
      ) : params.get("view") === "appeals" ? (
        <div className="section-stack">
          <Link to="/admin/assignments">
            {de ? "Zur Auftragsübersicht" : "Back to assignment overview"}
          </Link>
          <Suspense fallback={<Loading />}>
            <RemovalAppealsPanel actor={session!.user.id} />
          </Suspense>
        </div>
      ) : params.get("view") === "jobs" ? (
        <div className="section-stack">
          <div className="page-actions">
            <Button asChild variant="ghost">
              <Link to="/admin/assignments">
                {de ? "Zur Auftragsübersicht" : "Back to assignment overview"}
              </Link>
            </Button>
            <Button asChild>
              <Link to="/admin/assignments?create=job">
                {de ? "Auftrag anlegen" : "Create assignment"}
              </Link>
            </Button>
          </div>
          <Suspense fallback={<Loading />}>
            <OfferBoard />
          </Suspense>
        </div>
      ) : (
        <div className="section-stack">
          <section className="panel">
            <h2>{de ? "Kursdurchführungen" : "Course runs"}</h2>
            <p>
              {de
                ? "Kursinhalt, Unternehmen und Termine gemeinsam planen. Aus einer Durchführung wird ein Auftrag mit den gleichen Terminen."
                : "Plan course content, company and dates together. Create an assignment using the same course dates."}
            </p>
            <Button asChild>
              <Link to="/courses">{de ? "Kurse öffnen" : "Open courses"}</Link>
            </Button>
          </section>
          <section className="panel">
            <h2>
              {de
                ? "Aufträge & Dozentenzuweisung"
                : "Assignments & lecturer allocation"}
            </h2>
            <p>
              {de
                ? "Bestehende Aufträge öffnen, veröffentlichen und Dozent:innen für den gesamten Unterrichtsblock zuweisen."
                : "Open and publish assignments and allocate lecturers for complete teaching blocks."}
            </p>
            <div className="form-actions">
              {canImport && (
                <Button asChild variant="secondary">
                  <Link to="/admin/assignments?view=training-import">
                    {de
                      ? "Unterrichtsblöcke importieren"
                      : "Import teaching blocks"}
                  </Link>
                </Button>
              )}
              <Button asChild variant="secondary">
                <Link to="/admin/assignments?view=appeals">
                  {de ? "Einsprüche prüfen" : "Review appeals"}
                </Link>
              </Button>
              <Button asChild>
                <Link to="/admin/assignments?view=jobs">
                  {de ? "Aufträge verwalten" : "Manage assignments"}
                </Link>
              </Button>
              <Button asChild variant="secondary">
                <Link to="/admin/assignments?create=job">
                  {de
                    ? "Eigenständigen Auftrag anlegen"
                    : "Create standalone assignment"}
                </Link>
              </Button>
            </div>
          </section>
        </div>
      )}
    </>
  );
}
