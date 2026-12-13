/** Course template and run editors, including shared draft, schedule and review steps. */
import {
  lazy,
  Suspense,
  useEffect,
  useRef,
  useState,
  useId,
  useLayoutEffect,
  type ReactNode,
} from "react";
import { Link } from "react-router-dom";
import {
  useFieldArray,
  useForm,
  useWatch,
  type FieldErrors,
  type UseFormRegister,
} from "react-hook-form";
import { z } from "zod";
import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Trash2 } from "lucide-react";
import { DateTime } from "luxon";
import { SessionScroll } from "../../components/session-scroll";
import { TimeZoneOptions } from "../../components/time-zone-options";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { topicsQuery } from "../../lib/queries";
import { db } from "../../lib/supabase";
import { currencyCodes } from "../../lib/currencies";
import type { Topic } from "../../lib/types";
import type { calendarCourseSchedule } from "../../lib/course-calendar-link";
import {
  dateTime,
  validZone,
  zonedInstantForScheduleEdit,
  compareScheduleInstants,
  validScheduleIntervals,
} from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { selectableTopics } from "../taxonomy/selection";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import {
  changeCandidatesQuery,
  lifecycleQuery,
  OfferPublicationAction,
  refreshJobState,
} from "@edition-course-offers";
import {
  type CourseRun,
  type Organisation,
  templatePlanningBudgetQuery,
  type Template,
} from "./data";
import {
  useCourseCreatorDraftSaver,
  type CourseCreatorDraft,
  type CourseCreatorSnapshot,
} from "./course-creator-drafts-api";
import { runSchema } from "./course-editor-schema";
import {
  courseOfferRateUnitSchema,
  courseTemplateFormSchema as templateSchema,
  courseTemplatePlanningBudgetSchema,
  templateTeachingUnitMinutes,
  type CourseTemplatePlanningBudget,
} from "./course-building-block-schema";
import "./i18n";
import "./styles.css";
import "./course-creator-drafts-i18n";

declare const __PORTAL_INTERNAL_EDITION__: boolean;

const CourseCreatorDraftSaveBar = lazy(() =>
  import("./course-creator-drafts").then(({ CourseCreatorDraftSaveBar }) => ({
    default: CourseCreatorDraftSaveBar,
  })),
);

import { operationalPresetSelection } from "./operational-preset-schema";

const OperationalPresetPicker = lazy(() =>
  import("./operational-presets").then(({ OperationalPresetPicker }) => ({
    default: OperationalPresetPicker,
  })),
);

type TemplateValues = z.infer<typeof templateSchema>;
const courseContentDetailFields = [
  "description",
  "syllabus",
  "prerequisites",
] as const;
type PlanningOrganisation = Pick<Organisation, "id" | "name"> &
  Partial<Pick<Organisation, "archived_at">>;
const sessionFields = runSchema.shape.sessions.element;
type CourseSessionFields = z.infer<typeof sessionFields>;

function enteredSessions(rows: CourseSessionFields[]) {
  return rows.filter(({ starts_at, ends_at }) => starts_at || ends_at);
}

const plannedSessions = z
  .array(sessionFields.extend({ starts_at: z.string(), ends_at: z.string() }))
  .transform(enteredSessions)
  .pipe(runSchema.shape.sessions);

const newCourseSchema = runSchema.extend({
  operational_preset: operationalPresetSelection.nullish(),
  template_id: z.union([z.uuid(), z.literal("")]),
});

/** Validate the draft without rounding unchanged stored instants or reordering submitted rows. */
function resolveCourseSessions(
  rows: z.infer<typeof runSchema>["sessions"],
  zone: string,
  origins: {
    zone: string;
    sessions: Map<string, { starts_at: string; ends_at: string }>;
  },
) {
  if (!rows.length) return null;
  const sessions = [];
  for (const row of rows) {
    const source = origins.sessions.get(row.source_session_id ?? "");
    const starts_at = zonedInstantForScheduleEdit(
      row.starts_at,
      zone,
      source?.starts_at,
      origins.zone,
    );
    const ends_at = zonedInstantForScheduleEdit(
      row.ends_at,
      zone,
      source?.ends_at,
      origins.zone,
    );
    if (!starts_at || !ends_at) return null;
    sessions.push({ starts_at, ends_at });
  }
  if (!validScheduleIntervals(sessions)) return null;
  return sessions;
}

async function saveCourseTemplate(
  values: z.infer<typeof templateSchema>,
  id: string | null,
  owner?: string,
  planningBudget?: CourseTemplatePlanningBudget | null,
) {
  requireOnline();
  const request = db().rpc("save_course_template", {
    p_id: id,
    p_payload: {
      ...values,
      ...(owner ? { owner_organisation_id: owner } : {}),
      ...(planningBudget === undefined
        ? {}
        : { planning_budget: planningBudget }),
    },
  });
  if (__PORTAL_INTERNAL_EDITION__)
    request.setHeader("X-Luminovia-Editor", "course-v1");
  const { data, error } = await request;
  if (error) throw error;
  return z.uuid().parse(data);
}

function CourseContentFields({
  register,
  errors,
  topics,
  selectedTopicIds,
  onTopicsChange,
  compact = false,
}: {
  register: UseFormRegister<TemplateValues>;
  errors: FieldErrors<TemplateValues>;
  topics: Topic[];
  selectedTopicIds: string[];
  onTopicsChange: (ids: string[]) => void;
  compact?: boolean;
}) {
  const { t, i18n } = useTranslation("operations");
  const [search, setSearch] = useState("");
  const [opened, setOpened] = useState(false);
  const query = search.trim().toLocaleLowerCase(i18n.language);
  const de = i18n.language.startsWith("de");
  const label = (topic: Topic) => (de ? topic.label_de : topic.label_en);
  const selected = new Set(selectedTopicIds);
  const available = selectableTopics(topics, selectedTopicIds);
  // RHF owns the selection independently of the visible search results.
  const availableTopics = opened
    ? available
        .filter((topic) =>
          [topic.label_de, topic.label_en].some((value) =>
            value.toLocaleLowerCase(i18n.language).includes(query),
          ),
        )
        .sort((a, b) => label(a).localeCompare(label(b), i18n.language))
    : [];
  const topicGroups = (["topic", "tool", "language"] as const)
    .map((kind) => ({
      kind,
      entries: availableTopics.filter((entry) => entry.kind === kind),
    }))
    .filter(({ entries }) => entries.length > 0);
  const detailFields = courseContentDetailFields.map((key) => (
    <Field
      key={key}
      id={`template-${key}`}
      label={t(key)}
      error={Boolean(errors[key])}
    >
      <textarea
        id={`template-${key}`}
        rows={key === "syllabus" && !compact ? 6 : 3}
        {...register(key)}
      />
    </Field>
  ));
  return (
    <>
      <Field
        id="template-title"
        label={t("title")}
        error={Boolean(errors.title)}
      >
        <input id="template-title" {...register("title")} />
      </Field>
      {detailFields}
      {available.length > 0 && (
        <details
          className="operations-topic-picker"
          onToggle={(event) => {
            if (
              event.target === event.currentTarget &&
              event.currentTarget.open
            )
              setOpened(true);
          }}
        >
          <summary>
            {t("courseTaxonomyPicker", { count: selectedTopicIds.length })}
          </summary>
          {opened && (
            <>
              <Field
                id="template-taxonomy-search"
                label={t("courseTaxonomySearch")}
              >
                <input
                  id="template-taxonomy-search"
                  type="search"
                  value={search}
                  onChange={(event) => setSearch(event.currentTarget.value)}
                />
              </Field>
              {topicGroups.length === 0 && (
                <p role="status" className="muted">
                  {t("courseTaxonomyEmpty")}
                </p>
              )}
              <div className="operations-topic-groups">
                {topicGroups.map(({ kind, entries }) => (
                  <fieldset className="operations-topic-field" key={kind}>
                    <legend>{t(`courseCatalogueKind.${kind}`)}</legend>
                    <div className="operations-topic-options">
                      {entries.map((topic) => (
                        <label className="checkbox-label" key={topic.id}>
                          <input
                            type="checkbox"
                            checked={selected.has(topic.id)}
                            onChange={(event) =>
                              onTopicsChange(
                                event.currentTarget.checked
                                  ? [...selectedTopicIds, topic.id]
                                  : selectedTopicIds.filter(
                                      (id) => id !== topic.id,
                                    ),
                              )
                            }
                          />
                          <span>
                            {label(topic)}
                            {topic.archived_at && (
                              <> ({t("taxonomy:archived")})</>
                            )}
                          </span>
                        </label>
                      ))}
                    </div>
                  </fieldset>
                ))}
              </div>
            </>
          )}
        </details>
      )}
    </>
  );
}

interface TemplateFormProps {
  original?: Template;
  organisations: PlanningOrganisation[];
  companyOnly: boolean;
  forNewCourse?: boolean;
  onDone: (id: string) => void;
}

/** Load the existing authorized budget before exposing editable defaults. */
export function TemplateForm(props: TemplateFormProps) {
  const actor = useAuth().session!.user.id;
  const budget = useQuery(
    templatePlanningBudgetQuery(actor, props.original?.id),
  );
  if (props.original && budget.isPending) return <Loading />;
  if (budget.isError) return <ErrorState retry={() => void budget.refetch()} />;
  return <TemplateFormFields {...props} budget={budget.data ?? null} />;
}

/** Edit reusable template data and its optional budget in the same transaction. */
function TemplateFormFields({
  original,
  organisations,
  companyOnly,
  onDone,
  forNewCourse = false,
  budget,
}: TemplateFormProps & { budget: CourseTemplatePlanningBudget | null }) {
  const { t } = useTranslation("operations");
  const { t: common } = useTranslation();
  const client = useQueryClient();
  const online = useOnline();
  const topics = useQuery(topicsQuery);
  const [budgetAmount, setBudgetAmount] = useState(
    budget ? String(budget.amount) : "",
  );
  const [budgetCurrency, setBudgetCurrency] = useState(
    budget?.currency ?? "EUR",
  );
  const [budgetUnit, setBudgetUnit] = useState(
    budget?.rate_unit ?? "fixed_total",
  );
  const [budgetEdited, setBudgetEdited] = useState(false);
  const enteredBudget = budgetAmount.trim()
    ? courseTemplatePlanningBudgetSchema.safeParse({
        amount: Number(budgetAmount.replace(",", ".")),
        currency: budgetCurrency,
        ...(budgetUnit !== "fixed_total" && { rate_unit: budgetUnit }),
      })
    : null;
  const [owner, setOwner] = useState(
    original?.owner_organisation_id ??
      (companyOnly ? organisations[0]?.id : "") ??
      "",
  );
  const {
    register,
    control,
    setValue,
    handleSubmit,
    formState: { errors },
  } = useForm<z.infer<typeof templateSchema>>({
    resolver: zodResolver(templateSchema),
    defaultValues: {
      title: original?.title ?? "",
      exam_required: original?.exam_required ?? false,
      description: original?.description ?? "",
      syllabus: original?.syllabus ?? "",
      prerequisites: original?.prerequisites ?? "",
      topic_ids:
        original?.course_template_topics.map((topic) => topic.topic_id) ?? [],
      archived: Boolean(original?.archived_at),
    },
  });
  const selectedTopicIds = useWatch({ control, name: "topic_ids" }) ?? [];
  const save = useMutation({
    mutationFn: (values: z.infer<typeof templateSchema>) =>
      saveCourseTemplate(
        values,
        original?.id ?? null,
        companyOnly || !original?.owner_organisation_id ? owner : undefined,
        budgetEdited ? (enteredBudget?.data ?? null) : undefined,
      ),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["operations"] });
    },
  });
  if (topics.isPending) return <Loading />;
  if (topics.isError) return <ErrorState retry={() => void topics.refetch()} />;
  return (
    <form
      noValidate
      onSubmit={handleSubmit((v) => {
        if (enteredBudget?.success === false) return;
        // A confirmed save refreshes the catalogue even if the user left the editor.
        // Only advance the workflow while this editing session is still mounted.
        save.mutate(v, { onSuccess: onDone });
      })}
    >
      <Field id="template-owner" label={t("templateOwner")}>
        <select
          id="template-owner"
          value={owner}
          disabled={companyOnly || Boolean(original?.owner_organisation_id)}
          onChange={(event) => setOwner(event.target.value)}
        >
          {!companyOnly && <option value="">{t("internalTemplate")}</option>}
          {organisations
            .filter(
              (organisation) =>
                !organisation.archived_at || organisation.id === owner,
            )
            .map((organisation) => (
              <option key={organisation.id} value={organisation.id}>
                {organisation.name}
              </option>
            ))}
        </select>
      </Field>
      <CourseContentFields
        register={register}
        errors={errors}
        topics={topics.data}
        selectedTopicIds={selectedTopicIds}
        onTopicsChange={(ids) =>
          setValue("topic_ids", ids, { shouldDirty: true })
        }
      />
      <div className="field">
        <label className="checkbox-label">
          <input
            type="checkbox"
            aria-describedby="template-exam-hint"
            {...register("exam_required")}
          />
          {t("examRequired")}
        </label>
        <span id="template-exam-hint" className="muted">
          {t("templateExamHint")}
        </span>
      </div>
      <fieldset>
        <legend>{t("courseTemplateBudget")}</legend>
        <div className="form-row">
          <Field
            id="template-budget-unit"
            label={t("courseTemplateBudgetUnit")}
          >
            <select
              id="template-budget-unit"
              value={budgetUnit}
              onChange={(event) => {
                const unit = courseOfferRateUnitSchema.safeParse(
                  event.currentTarget.value,
                );
                if (!unit.success) return;
                setBudgetUnit(unit.data);
                setBudgetEdited(true);
              }}
            >
              {courseOfferRateUnitSchema.options.map((unit) => (
                <option key={unit} value={unit}>
                  {common(unit)}
                </option>
              ))}
            </select>
          </Field>
          <Field
            id="template-budget-amount"
            label={t(
              budgetUnit === "fixed_total"
                ? "courseTemplateBudgetAmount"
                : "courseTemplateBudgetRate",
            )}
          >
            <input
              id="template-budget-amount"
              value={budgetAmount}
              inputMode="decimal"
              maxLength={14}
              aria-invalid={enteredBudget?.success === false || undefined}
              onChange={(event) => {
                setBudgetAmount(event.currentTarget.value);
                setBudgetEdited(true);
              }}
            />
          </Field>
          <Field
            id="template-budget-currency"
            label={t("courseTemplateBudgetCurrency")}
          >
            <select
              id="template-budget-currency"
              value={budgetCurrency}
              onChange={(event) => {
                const currency = currencyCodes.find(
                  (code) => code === event.currentTarget.value,
                );
                if (!currency) return;
                setBudgetCurrency(currency);
                setBudgetEdited(true);
              }}
            >
              {currencyCodes.map((currency) => (
                <option key={currency}>{currency}</option>
              ))}
            </select>
          </Field>
        </div>
        <p className="muted">{t("courseTemplateBudgetHint")}</p>
        {budgetUnit === "per_teaching_unit" && (
          <p className="muted">
            {t("courseTemplateBudgetTeachingUnit", {
              minutes: templateTeachingUnitMinutes,
            })}
          </p>
        )}
        {enteredBudget?.success === false && (
          <Notice kind="error">{t("courseTemplateBudgetInvalid")}</Notice>
        )}
      </fieldset>
      {!forNewCourse && (
        <label className="checkbox-label">
          <input type="checkbox" {...register("archived")} />
          {t("archive")}
        </label>
      )}
      <Button disabled={!online || save.isPending || (companyOnly && !owner)}>
        {t(forNewCourse ? "saveTemplateAndPlan" : "save")}
      </Button>
      {save.isError && (
        <Notice kind="error">
          {t(
            save.error.message === "Company framework contract required"
              ? "companyFrameworkRequired"
              : save.error.message === "course_locked"
                ? companyOnly
                  ? "companyTemplateLocked"
                  : "locked"
                : "error",
          )}
        </Notice>
      )}
    </form>
  );
}

/** Keep the same registered inputs and draft across all creation steps. */
const courseSteps = ["information", "delivery", "schedule", "review"] as const;
type CourseStep = (typeof courseSteps)[number];

/** Plan a run from a template with specific local times, customer and delivery mode. */
export function RunForm({
  original,
  companyDraftRevision,
  templates,
  organisations,
  initialTemplateId,
  initialSchedule,
  creator,
  academy = false,
  sourceSearch,
  preferDirectAssignment = false,
  reloadCreator,
  companyOnly,
  focusTarget,
  canPrepareOffer,
  onDone,
  onBusy,
  onEditDirtyChange,
  onDraftPendingChange,
  onUnconfirmedSnapshot,
}: {
  original?: CourseRun;
  companyDraftRevision?: string;
  templates: (Pick<Template, "id" | "title"> &
    Partial<
      Pick<
        Template,
        | "owner_organisation_id"
        | "archived_at"
        | "building_block_id"
        | "exam_required"
      >
    >)[];
  organisations: PlanningOrganisation[];
  initialTemplateId?: string;
  initialSchedule?: ReturnType<typeof calendarCourseSchedule>;
  creator?: {
    id: string;
    saved?: CourseCreatorDraft;
    recovered?: CourseCreatorSnapshot;
  };
  academy?: boolean;
  sourceSearch?: ReactNode;
  preferDirectAssignment?: boolean;
  reloadCreator?: () => Promise<void>;
  companyOnly: boolean;
  focusTarget?: "schedule" | "organisation" | "delivery";
  canPrepareOffer: boolean;
  onDone: (
    result: "template" | "run",
    offerRun?: string,
    savedRun?: string,
  ) => void;
  onBusy: (busy: boolean) => void;
  onEditDirtyChange?: (dirty: boolean) => void;
  onDraftPendingChange?: (pending: boolean) => void;
  onUnconfirmedSnapshot?: (snapshot: CourseCreatorSnapshot | null) => void;
}) {
  const { t, i18n } = useTranslation("operations");
  const creatorText = useTranslation("courseCreator").t;
  const promoteOffer = focusTarget === "organisation";
  const draftOnly = Boolean(initialTemplateId) && !original && !creator;
  const stepId = useId();
  const [step, setStep] = useState<CourseStep>(
    focusTarget === "schedule" || focusTarget === "delivery"
      ? focusTarget
      : "information",
  );
  const stepHeadings = useRef<Partial<Record<CourseStep, HTMLHeadingElement>>>(
    {},
  );
  const pendingStepFocus = useRef<(() => void) | undefined>(undefined);
  /** Apply focus after the target step is visible and its controls can receive focus. */
  function goToStep(
    next: CourseStep,
    focus = () => stepHeadings.current[next]?.focus(),
  ) {
    if (next === step) focus();
    else {
      pendingStepFocus.current = focus;
      setStep(next);
    }
  }
  const { session } = useAuth();
  const actor = session!.user.id;
  const draftSaver = useCourseCreatorDraftSaver(
    actor,
    creator?.id,
    creator?.saved?.revision,
  );
  const online = useOnline();
  const client = useQueryClient();
  const topics = useQuery({ ...topicsQuery, enabled: !academy });
  const topicsReady = academy || topics.isSuccess;
  const initialDraft = creator?.recovered ?? creator?.saved?.payload;
  const content = useForm<TemplateValues>({
    resolver: zodResolver(templateSchema),
    defaultValues: initialDraft?.content ?? {
      title: "",
      description: "",
      syllabus: "",
      prerequisites: "",
      topic_ids: [],
      archived: false,
    },
  });
  const topicIds =
    useWatch({ control: content.control, name: "topic_ids" }) ?? [];
  const [templateRetained, setTemplateRetained] = useState(false);
  const createdTemplate = useRef<{
    id: string;
    value: string;
    owner: string;
  } | null>(null);
  const [timeError, setTimeError] = useState(false);
  const [sessionOrigins, setSessionOrigins] = useState(() => ({
    zone: original?.time_zone ?? "Europe/Berlin",
    sessions: new Map(
      original?.course_sessions.map(({ id, starts_at, ends_at }) => [
        id,
        { starts_at, ends_at },
      ]) ?? [],
    ),
  }));
  const schema = original
    ? newCourseSchema
    : newCourseSchema.extend({ sessions: plannedSessions });
  const {
    register,
    control,
    getValues,
    handleSubmit,
    setValue,
    setFocus,
    formState: { errors, isDirty, dirtyFields },
  } = useForm<z.infer<typeof newCourseSchema>>({
    resolver: zodResolver(
      academy ? schema.extend({ organisation_id: z.uuid() }) : schema,
    ),
    shouldFocusError: Boolean(original),
    defaultValues: initialDraft?.run ?? {
      template_id: original?.template_id ?? initialTemplateId ?? "",
      organisation_id:
        original?.organisation_id ??
        templates.find(({ id }) => id === initialTemplateId)
          ?.owner_organisation_id ??
        "",
      time_zone:
        original?.time_zone ??
        initialSchedule?.time_zone ??
        (academy
          ? Intl.DateTimeFormat().resolvedOptions().timeZone
          : "Europe/Berlin"),
      delivery_type: original?.delivery_type ?? "online",
      venue: original?.venue ?? "",
      teaching_language: original?.teaching_language ?? "",
      archived: Boolean(original?.archived_at),
      sessions: original
        ? [...original.course_sessions]
            .sort((a, b) => a.starts_at.localeCompare(b.starts_at))
            .map((s) => ({
              source_session_id: s.id,
              starts_at: DateTime.fromISO(s.starts_at)
                .setZone(original.time_zone)
                .toFormat("yyyy-MM-dd'T'HH:mm"),
              ends_at: DateTime.fromISO(s.ends_at)
                .setZone(original.time_zone)
                .toFormat("yyyy-MM-dd'T'HH:mm"),
            }))
        : [
            {
              starts_at: initialSchedule?.starts_at ?? "",
              ends_at: initialSchedule?.ends_at ?? "",
            },
          ],
    },
  });
  useLayoutEffect(() => {
    onEditDirtyChange?.(isDirty);
  }, [isDirty, onEditDirtyChange]);
  useLayoutEffect(() => () => onEditDirtyChange?.(false), [onEditDirtyChange]);
  const editedSessions = useWatch({ control, name: "sessions" }) ?? [];
  // Only the creator observes the complete unsaved form. Normal course editing
  // continues to subscribe to the specific fields needed for its existing UI.
  const creatorRunValues = useWatch({ control, disabled: !creator });
  const creatorContentValues = useWatch({
    control: content.control,
    disabled: !creator,
  });
  const editedSessionCount = editedSessions.filter(
    (entry) => entry.starts_at || entry.ends_at,
  ).length;
  const schedule = useRef<HTMLFieldSetElement>(null);
  function focusScheduleError() {
    if (original) schedule.current?.focus();
    else goToStep("schedule", () => schedule.current?.focus());
  }
  useLayoutEffect(() => {
    const focus = pendingStepFocus.current;
    pendingStepFocus.current = undefined;
    focus?.();
  }, [step]);
  useEffect(() => {
    if (!focusTarget) return;
    const frame = requestAnimationFrame(() => {
      if (focusTarget === "schedule") schedule.current?.focus();
      else if (focusTarget === "delivery") setFocus("delivery_type");
      else setFocus("organisation_id");
    });
    return () => cancelAnimationFrame(frame);
  }, [focusTarget, setFocus]);
  const { fields, append, remove } = useFieldArray({
    control,
    name: "sessions",
  });
  const selectedTemplateId = useWatch({ control, name: "template_id" });
  const zone = useWatch({ control, name: "time_zone" });
  const selectedOrganisationId = useWatch({ control, name: "organisation_id" });
  const adoptedPreset = useWatch({ control, name: "operational_preset" });
  const legacyDelivery = useWatch({ control, name: "delivery_type" });
  const matchingPreset =
    adoptedPreset?.organisation_id === selectedOrganisationId
      ? adoptedPreset
      : undefined;
  const activeOrganisation = organisations.some(
    (org) => org.id === selectedOrganisationId && !org.archived_at,
  );
  const selectedTemplate = templates.find(
    (item) => item.id === selectedTemplateId,
  );
  // The run can explicitly override a template in either direction. Leaving
  // it unset lets a change of template update the inherited setting.
  const examOverride = useWatch({ control, name: "exam_required" });
  const examDefault = !selectedTemplateId
    ? t("examNo")
    : selectedTemplate?.exam_required === undefined
      ? t("examFromTemplate")
      : t("templateExamDefault", {
          value: t(selectedTemplate.exam_required ? "examYes" : "examNo"),
        });
  const examSummary =
    examOverride === undefined
      ? examDefault
      : t(examOverride ? "examYes" : "examNo");
  const currentOrganisation = organisations.find(
    (item) => item.id === original?.organisation_id,
  );
  const fixedCompanySource = companyOnly && Boolean(original);
  const needsContent = !original && !selectedTemplateId;
  const linkedJobs = academy ? [] : (original?.jobs ?? []);
  const canContinueToOffer =
    canPrepareOffer &&
    !original?.archived_at &&
    !draftOnly &&
    (promoteOffer || !original) &&
    !linkedJobs.some(({ status }) =>
      ["draft", "published", "filled"].includes(status),
    );
  const linked = linkedJobs.length > 0;
  const linkedJob = linkedJobs.length === 1 ? linkedJobs[0] : undefined;
  const lifecycle = useQuery({
    ...lifecycleQuery(actor, linkedJob?.id ?? ""),
    enabled: Boolean(linkedJob) && online,
  });
  const linkedDetails =
    lifecycle.isSuccess && online ? lifecycle.data : undefined;
  const canEditCourseDetails =
    !linked || linkedDetails?.can_edit_course_details === true;
  const canEditCompany =
    !linked || linkedDetails?.can_reassign_company === true;
  const canEditSchedule = !linked || linkedDetails?.can_edit_schedule === true;
  const candidates = useQuery({
    ...changeCandidatesQuery(actor),
    // The exact direct editor does not need the platform-wide candidate list.
    // Load candidates only for the existing coordinated amendment path.
    enabled:
      online &&
      linked &&
      !preferDirectAssignment &&
      !canEditSchedule &&
      (!linkedJob || lifecycle.isSuccess),
  });
  const scheduleCandidates =
    candidates.isEnabled && candidates.isSuccess
      ? candidates.data.filter(
          (candidate) =>
            candidate.schedule_editable &&
            linkedJobs.some((job) => job.id === candidate.current.job_id),
        )
      : [];
  const reviewedJobVersion = useRef<number>(undefined);
  useEffect(() => {
    if (reviewedJobVersion.current === undefined && linkedDetails) {
      reviewedJobVersion.current = linkedDetails.version;
    }
  }, [linkedDetails]);
  const linkedRequest = useRef<{ payloadKey: string; id: string }>(undefined);

  const withdrawableJobId =
    linkedJob?.status === "published" &&
    linkedDetails?.can_manage &&
    linkedDetails.confirmed_count === 0 &&
    linkedDetails.claims.length === 0
      ? linkedJob.id
      : undefined;
  const publicationJobs = linkedJobs.filter(
    ({ id, status }) => status === "draft" || id === withdrawableJobId,
  );
  function changeZone(next: string) {
    if (!validZone(next) || next === zone) return;
    const previous = sessionOrigins;
    const rebased = [];
    for (const row of getValues("sessions")) {
      const source = previous.sessions.get(row.source_session_id ?? "");
      const starts_at = row.starts_at
        ? zonedInstantForScheduleEdit(
            row.starts_at,
            zone,
            source?.starts_at,
            previous.zone,
          )
        : "";
      const ends_at = row.ends_at
        ? zonedInstantForScheduleEdit(
            row.ends_at,
            zone,
            source?.ends_at,
            previous.zone,
          )
        : "";
      if (starts_at === null || ends_at === null) {
        setTimeError(true);
        return;
      }
      rebased.push({
        id: row.source_session_id ?? crypto.randomUUID(),
        starts_at,
        ends_at,
      });
    }
    setSessionOrigins({
      zone: next,
      sessions: new Map(
        rebased.map(({ id, starts_at, ends_at }) => [
          id,
          { starts_at, ends_at },
        ]),
      ),
    });
    for (const [index, row] of rebased.entries()) {
      setValue(`sessions.${index}.source_session_id`, row.id);
      for (const endpoint of ["starts_at", "ends_at"] as const) {
        setValue(
          `sessions.${index}.${endpoint}`,
          row[endpoint]
            ? DateTime.fromISO(row[endpoint], { zone: next }).toFormat(
                "yyyy-MM-dd'T'HH:mm",
              )
            : "",
        );
      }
    }
    setValue("time_zone", next, { shouldDirty: true, shouldValidate: true });
    setTimeError(false);
  }

  const save = useMutation({
    onMutate: () => onBusy(true),
    mutationFn: async (
      intent:
        | { kind: "template"; content: TemplateValues; owner?: string }
        | {
            kind: "run";
            values: z.infer<typeof newCourseSchema>;
            content?: TemplateValues;
            offer?: boolean;
          },
    ) => {
      requireOnline();
      setTimeError(false);
      if (intent.kind === "template") {
        await saveCourseTemplate(
          intent.content,
          createdTemplate.current?.id ?? null,
          intent.owner,
        );
        return { kind: "template" } as const;
      }
      const { values } = intent;
      const sessions = resolveCourseSessions(
        values.sessions,
        values.time_zone,
        sessionOrigins,
      );
      if (!sessions) {
        setTimeError(true);
        focusScheduleError();
        throw new Error("time");
      }
      if (creator) {
        const {
          template_id,
          organisation_id,
          time_zone,
          delivery_type,
          teaching_language,
          exam_required,
          venue,
        } = values;
        const fields = intent.content;
        const adoption =
          values.operational_preset?.organisation_id === organisation_id
            ? values.operational_preset
            : null;
        const receipt = await draftSaver.write(
          { run: getValues(), content: content.getValues() },
          {
            run: {
              template_id,
              organisation_id,
              time_zone,
              delivery_type,
              teaching_language,
              ...(exam_required === undefined ? {} : { exam_required }),
              venue,
              sessions,
              ...(adoption
                ? {
                    operational_preset: {
                      id: adoption.id,
                      revision: adoption.revision,
                      apply_delivery: adoption.apply_delivery,
                    },
                  }
                : {}),
            },
            content: fields
              ? {
                  title: fields.title,
                  description: fields.description,
                  syllabus: fields.syllabus,
                  prerequisites: fields.prerequisites,
                  topic_ids: fields.topic_ids,
                }
              : null,
            next_action: intent.offer ? "offer" : "course",
          },
        );
        if (!receipt?.course_run_id) throw new Error("missing course receipt");
        return {
          kind: "run",
          offerRun:
            receipt.next_action === "offer" ? receipt.course_run_id : undefined,
          savedRun: receipt.course_run_id,
        } as const;
      }
      let templateId = values.template_id;
      if (!templateId && intent.content) {
        const value = JSON.stringify([intent.content, values.organisation_id]);
        const previous = createdTemplate.current;
        if (!previous || previous.value !== value) {
          const id = await saveCourseTemplate(
            intent.content,
            previous?.owner === values.organisation_id ? previous.id : null,
            values.organisation_id,
          );
          if (!id) throw new Error("missing course template");
          createdTemplate.current = {
            id,
            value,
            owner: values.organisation_id,
          };
          setTemplateRetained(true);
        }
        templateId = createdTemplate.current!.id;
      }
      const { teaching_language, exam_required, ...runValues } = values;
      const payload = {
        ...runValues,
        ...(!original && exam_required !== undefined ? { exam_required } : {}),
        ...(teaching_language !== undefined &&
        teaching_language !== (original?.teaching_language ?? "")
          ? { teaching_language }
          : {}),
        template_id: templateId,
        sessions,
        published: original?.published ?? false,
      };
      let offerChange:
        { expected_job_version: number; job_request_id: string } | undefined;
      if (linked && original) {
        const ordered = [...sessions].sort(
          (a, b) => compareScheduleInstants(a.starts_at, b.starts_at) ?? 0,
        );
        const originalSessions = [...original.course_sessions].sort(
          (a, b) => compareScheduleInstants(a.starts_at, b.starts_at) ?? 0,
        );
        const scheduleChanged =
          ordered.length !== originalSessions.length ||
          ordered.some(
            (row, index) =>
              compareScheduleInstants(
                row.starts_at,
                originalSessions[index].starts_at,
              ) !== 0 ||
              compareScheduleInstants(
                row.ends_at,
                originalSessions[index].ends_at,
              ) !== 0,
          );
        const detailsChanged =
          templateId !== original.template_id ||
          values.delivery_type !== original.delivery_type ||
          values.time_zone !== original.time_zone;
        const companyChanged =
          (values.organisation_id || null) !== original.organisation_id;
        if (detailsChanged || companyChanged || scheduleChanged) {
          const version = reviewedJobVersion.current;
          if (
            version === undefined ||
            !linkedDetails ||
            (detailsChanged && !canEditCourseDetails) ||
            (companyChanged && !canEditCompany) ||
            (scheduleChanged && !canEditSchedule)
          ) {
            throw new Error("course_locked");
          }
          const payloadKey = JSON.stringify(payload);
          if (linkedRequest.current?.payloadKey !== payloadKey)
            linkedRequest.current = { payloadKey, id: crypto.randomUUID() };
          offerChange = {
            expected_job_version: version,
            job_request_id: linkedRequest.current.id,
          };
        }
      }
      const request = {
        p_id: original?.id ?? null,
        p_payload: { ...payload, ...offerChange },
      };
      let response;
      if (companyOnly && original) {
        if (!companyDraftRevision)
          throw new Error("company_course_draft_revision_required");
        const { client, session: current } = await checkedMutationSession(
          actor,
          session,
        );
        response = await client
          .rpc("save_course_run", {
            ...request,
            p_payload: {
              ...request.p_payload,
              expected_revision: companyDraftRevision,
            },
          })
          .setHeader("X-Luminovia-Editor", "course-v1")
          .setHeader("Authorization", `Bearer ${current.access_token}`);
      } else {
        const save = db().rpc("save_course_run", request);
        // Company transfers and linked offers require their coordinated
        // change workflows. Only independent schedules use the editor DAO.
        if (
          __PORTAL_INTERNAL_EDITION__ &&
          !linked &&
          (!original ||
            (values.organisation_id || null) === original.organisation_id)
        )
          save.setHeader("X-Luminovia-Editor", "course-v1");
        response = await save;
      }
      const { data, error } = response;
      if (error) throw error;
      return {
        kind: "run",
        offerRun: intent.offer && typeof data === "string" ? data : undefined,
        savedRun: typeof data === "string" ? data : undefined,
      } as const;
    },
    onSuccess: (result) => {
      onDone(
        result.kind,
        result.kind === "run" ? result.offerRun : undefined,
        result.kind === "run" ? result.savedRun : undefined,
      );
      if (linked) void refreshJobState(client);
      else void client.invalidateQueries({ queryKey: ["operations"] });
    },
    onError: () => {
      if (createdTemplate.current)
        void client.invalidateQueries({
          queryKey: ["operations", "templates"],
        });
    },
    onSettled: () => onBusy(false),
  });

  const submitRun = (offer = false) =>
    handleSubmit(
      async (values) => {
        if (save.isPending || (offer && !activeOrganisation)) return;
        const draft = !values.template_id
          ? await content.trigger(undefined, { shouldFocus: Boolean(original) })
          : true;
        if (!draft) {
          if (!original) {
            // The review step hides the content controls. Focus the first
            // invalid field once Information and any invalid details reopen.
            const invalidField = (
              ["title", ...courseContentDetailFields] as const
            ).find((field) => content.getFieldState(field).invalid);
            goToStep(
              "information",
              invalidField ? () => content.setFocus(invalidField) : undefined,
            );
          }
          return;
        }
        const fields = !values.template_id
          ? templateSchema.parse(content.getValues())
          : undefined;
        save.mutate({
          kind: "run",
          values,
          content: fields,
          offer,
        });
      },
      (invalid) => {
        if (original) return;
        if (invalid.sessions || invalid.time_zone) {
          setTimeError(true);
          focusScheduleError();
        } else {
          goToStep(
            invalid.venue || invalid.delivery_type ? "delivery" : "information",
          );
        }
      },
    );
  const stepTitle = (item: CourseStep) =>
    creatorText(item === "review" ? "reviewStep" : item);
  const heading = (item: CourseStep) =>
    !original && (
      <h3
        id={`${stepId}-${item}-title`}
        tabIndex={-1}
        ref={(node) => {
          if (node) stepHeadings.current[item] = node;
          else delete stepHeadings.current[item];
        }}
      >
        {item === "schedule" ? creatorText("scheduleHeading") : stepTitle(item)}
      </h3>
    );
  const stepIndex = courseSteps.indexOf(step);
  const nextStep = courseSteps[stepIndex + 1];
  const previousStep = courseSteps[stepIndex - 1];
  const reviewSessions =
    !original && step === "review"
      ? resolveCourseSessions(
          enteredSessions(editedSessions),
          zone,
          sessionOrigins,
        )
      : null;
  async function advance() {
    if (!nextStep || save.isPending) return;
    if (step === "information" && needsContent) {
      if (!(await content.trigger(undefined, { shouldFocus: true }))) return;
    }
    if (step === "schedule") {
      const rows = enteredSessions(getValues("sessions"));
      const invalid =
        rows.length > 0 && !resolveCourseSessions(rows, zone, sessionOrigins);
      setTimeError(invalid);
      if (invalid) {
        focusScheduleError();
        return;
      }
    }
    goToStep(nextStep);
  }

  return (
    <form
      className="course-run-editor"
      noValidate
      onSubmit={(event) => {
        if (!original && nextStep) {
          event.preventDefault();
          void advance();
        } else void submitRun()(event);
      }}
    >
      {linked && (
        <div className="course-linked-edit">
          <p>
            {t(canEditSchedule ? "linkedRunEditableHelp" : "linkedRunHelp")}
          </p>
          <div className="course-linked-actions">
            {linkedJobs.map((job) => (
              <Button key={job.id} asChild variant="secondary">
                <Link to={`/jobs/${job.id}`}>
                  {t("openLinkedJob", { title: job.title })}
                </Link>
              </Button>
            ))}
          </div>
        </div>
      )}
      {!original && (
        <nav aria-label={creatorText("steps")} className="course-create-steps">
          <ol>
            {courseSteps.map((item, index) => (
              <li key={item}>
                <Button
                  type="button"
                  variant={step === item ? "secondary" : "ghost"}
                  aria-current={step === item ? "step" : undefined}
                  aria-controls={`${stepId}-${item}`}
                  onClick={() => goToStep(item)}
                >
                  <span aria-hidden="true">{index + 1}</span>
                  {item === "information"
                    ? creatorText("informationNav")
                    : stepTitle(item)}
                </Button>
              </li>
            ))}
          </ol>
        </nav>
      )}
      <div
        className={
          original
            ? "course-create-step"
            : "course-create-step course-information-step"
        }
        id={`${stepId}-information`}
        role={original ? undefined : "group"}
        aria-labelledby={original ? undefined : `${stepId}-information-title`}
        hidden={!original && step !== "information"}
      >
        {heading("information")}
        {canEditCourseDetails && !linked && !academy && !companyOnly && (
          <Field id="run-teaching-language" label={t("teachingLanguage")}>
            <select
              id="run-teaching-language"
              {...register("teaching_language")}
            >
              <option value="">{t("teachingLanguageUnset")}</option>
              <option value="de">{t("teachingLanguageGerman")}</option>
              <option value="en">{t("teachingLanguageEnglish")}</option>
            </select>
          </Field>
        )}
        {sourceSearch}
        <div className="course-run-source-fields">
          {(!canEditCourseDetails || !canEditCompany) && (
            <dl className="course-run-retained-details">
              {!canEditCourseDetails && (
                <>
                  <div>
                    <dt>{t("template")}</dt>
                    <dd>
                      {selectedTemplate?.title ?? t("courseRecordUnavailable")}
                    </dd>
                  </div>
                  <div>
                    <dt>{t("timezone")}</dt>
                    <dd>{zone}</dd>
                  </div>
                  <div>
                    <dt>{t("delivery")}</dt>
                    <dd>{t(original!.delivery_type)}</dd>
                  </div>
                </>
              )}
              {!canEditCompany && (
                <div>
                  <dt>{t("organisation")}</dt>
                  <dd>
                    {currentOrganisation?.name ??
                      t(
                        original?.organisation_id
                          ? "courseRecordUnavailable"
                          : "none",
                      )}
                  </dd>
                </div>
              )}
            </dl>
          )}
          {fixedCompanySource && (
            <dl className="course-run-retained-details">
              <input type="hidden" {...register("template_id")} />
              <input type="hidden" {...register("organisation_id")} />
              <div>
                <dt>{t("template")}</dt>
                <dd>
                  {selectedTemplate?.title ?? t("courseRecordUnavailable")}
                </dd>
              </div>
              <div>
                <dt>{t("organisation")}</dt>
                <dd>
                  {currentOrganisation?.name ?? t("courseRecordUnavailable")}
                </dd>
              </div>
            </dl>
          )}
          {canEditCourseDetails && !fixedCompanySource && (
            <Field
              id="run-template"
              label={t("template")}
              error={Boolean(errors.template_id)}
            >
              <select
                id="run-template"
                {...register("template_id", {
                  onChange: (event) => {
                    // Company planning is already bound to the selected company.
                    if (companyOnly || creator?.saved?.from_enquiry) return;
                    const owner = templates.find(
                      ({ id }) => id === event.target.value,
                    )?.owner_organisation_id;
                    if (owner) setValue("organisation_id", owner);
                  },
                })}
              >
                {!original && !companyOnly && (
                  <option value="">{t("newCourseContent")}</option>
                )}
                {original &&
                  !templates.some(
                    (template) => template.id === original.template_id,
                  ) && (
                    <option value={original.template_id}>
                      {t("courseRecordUnavailable")}
                    </option>
                  )}
                {templates
                  .filter(
                    (template) =>
                      (!template.archived_at ||
                        template.id === original?.template_id) &&
                      (!creator?.saved?.from_enquiry ||
                        !template.owner_organisation_id ||
                        template.owner_organisation_id ===
                          selectedOrganisationId),
                  )
                  .map((template) => (
                    <option value={template.id} key={template.id}>
                      {template.title}
                    </option>
                  ))}
              </select>
            </Field>
          )}
          {!original && (
            <Field
              id="run-exam"
              label={t("examRequired")}
              hint={t("runExamHint")}
            >
              <select
                id="run-exam"
                value={
                  selectedTemplateId && examOverride === undefined
                    ? "default"
                    : String(examOverride ?? false)
                }
                onChange={(event) => {
                  const value = event.target.value;
                  setValue(
                    "exam_required",
                    value === "default" ? undefined : value === "true",
                    { shouldDirty: true },
                  );
                }}
              >
                {selectedTemplateId && (
                  <option value="default">{examDefault}</option>
                )}
                <option value="true">{t("examYes")}</option>
                <option value="false">{t("examNo")}</option>
              </select>
            </Field>
          )}
          {creator?.saved?.from_enquiry && needsContent && (
            <p className="muted">{creatorText("enquirySourceReview")}</p>
          )}
          {creator?.saved?.from_enquiry && (
            <div className="field">
              <input type="hidden" {...register("organisation_id")} />
              <strong>{t("organisation")}</strong>
              <span>
                {organisations.find(({ id }) => id === selectedOrganisationId)
                  ?.name ?? t("courseRecordUnavailable")}
              </span>
            </div>
          )}
          {canEditCompany &&
            !fixedCompanySource &&
            !creator?.saved?.from_enquiry && (
              <Field
                id="run-org"
                label={t("organisation")}
                error={Boolean(errors.organisation_id)}
                hint={
                  focusTarget === "organisation"
                    ? t("offerOrganisationRequired")
                    : undefined
                }
              >
                <select id="run-org" {...register("organisation_id")}>
                  {!selectedTemplate?.owner_organisation_id &&
                    (!linked || !original?.organisation_id) && (
                      <option value="" disabled={linked || academy}>
                        {t(academy ? "learning:choose" : "none")}
                      </option>
                    )}
                  {original?.organisation_id && !currentOrganisation && (
                    <option value={original.organisation_id}>
                      {t("courseRecordUnavailable")}
                    </option>
                  )}
                  {organisations
                    .filter(
                      (org) =>
                        (!selectedTemplate?.owner_organisation_id ||
                          org.id === selectedTemplate.owner_organisation_id) &&
                        (!org.archived_at ||
                          org.id === original?.organisation_id),
                    )
                    .map((org) => (
                      <option
                        value={org.id}
                        key={org.id}
                        disabled={Boolean(org.archived_at)}
                      >
                        {org.name}
                      </option>
                    ))}
                </select>
              </Field>
            )}
          {creator &&
            !academy &&
            !companyOnly &&
            activeOrganisation &&
            selectedOrganisationId && (
              <Suspense fallback={null}>
                <OperationalPresetPicker
                  key={selectedOrganisationId}
                  actor={actor}
                  organisation={selectedOrganisationId}
                  applied={matchingPreset}
                  dirtyZone={Boolean(dirtyFields.time_zone || initialSchedule)}
                  dirtyDelivery={Boolean(
                    dirtyFields.delivery_type || dirtyFields.venue,
                  )}
                  disabled={save.isPending}
                  onApply={(preset, inheritZone, inheritDelivery) => {
                    const config = preset.config;
                    if (config.time_zone && inheritZone)
                      changeZone(config.time_zone);
                    if (config.delivery && inheritDelivery)
                      setValue(
                        "delivery_type",
                        config.delivery.mode === "onsite" ? "onsite" : "online",
                        { shouldDirty: true },
                      );
                    setValue(
                      "operational_preset",
                      {
                        id: preset.id,
                        revision: preset.revision,
                        organisation_id: selectedOrganisationId,
                        apply_delivery: Boolean(
                          config.delivery && inheritDelivery,
                        ),
                        starts_at: config.starts_at,
                        ends_at: config.ends_at,
                      },
                      { shouldDirty: true },
                    );
                  }}
                  onClear={() =>
                    setValue("operational_preset", null, { shouldDirty: true })
                  }
                />
              </Suspense>
            )}
          {needsContent &&
            (!academy && topics.isPending ? (
              <Loading />
            ) : !academy && topics.isError ? (
              <ErrorState retry={() => void topics.refetch()} />
            ) : (
              <CourseContentFields
                compact
                register={content.register}
                errors={content.formState.errors}
                topics={topics.data ?? []}
                selectedTopicIds={topicIds}
                onTopicsChange={(ids) =>
                  content.setValue("topic_ids", ids, { shouldDirty: true })
                }
              />
            ))}
        </div>
      </div>
      <div
        className="course-create-step"
        id={`${stepId}-delivery`}
        role={original ? undefined : "group"}
        aria-labelledby={original ? undefined : `${stepId}-delivery-title`}
        hidden={!original && step !== "delivery"}
      >
        {heading("delivery")}
        {canEditCourseDetails && (
          <Field id="run-delivery" label={t("delivery")}>
            <select
              id="run-delivery"
              {...register("delivery_type", {
                onChange: (event) => {
                  if (matchingPreset && event.target.value !== legacyDelivery) {
                    setValue(
                      "operational_preset",
                      { ...matchingPreset, apply_delivery: false },
                      { shouldDirty: true },
                    );
                  }
                },
              })}
            >
              <option value="online">{t("online")}</option>
              <option value="onsite">{t("onsite")}</option>
            </select>
          </Field>
        )}
        <Field
          id="run-venue"
          label={t("venue")}
          hint={original ? undefined : creatorText("venueOptional")}
          error={Boolean(errors.venue)}
        >
          <input
            id="run-venue"
            {...register("venue", {
              onChange: () =>
                matchingPreset?.apply_delivery &&
                setValue(
                  "operational_preset",
                  { ...matchingPreset, apply_delivery: false },
                  { shouldDirty: true },
                ),
            })}
          />
        </Field>
      </div>
      <div
        className="course-create-step"
        id={`${stepId}-schedule`}
        role={original ? undefined : "group"}
        aria-labelledby={original ? undefined : `${stepId}-schedule-title`}
        hidden={!original && step !== "schedule"}
      >
        {heading("schedule")}
        {canEditCourseDetails && (
          <Field
            id="run-zone"
            label={t("timezone")}
            hint={t("courseZoneHelp")}
            error={Boolean(errors.time_zone)}
          >
            <select
              id="run-zone"
              {...register("time_zone")}
              value={zone}
              onChange={(event) => changeZone(event.target.value)}
            >
              <TimeZoneOptions current={original?.time_zone ?? zone} />
            </select>
          </Field>
        )}
        <fieldset
          className="course-session-fields"
          ref={schedule}
          tabIndex={-1}
          aria-describedby={timeError ? "run-schedule-error" : undefined}
        >
          <legend>{t("sessions")}</legend>
          {timeError && (
            <div id="run-schedule-error">
              <Notice kind="error">{t("timeInvalid")}</Notice>
            </div>
          )}
          {canEditSchedule ? (
            <>
              <SessionScroll label={t("sessions")}>
                {fields.map((field, index) => (
                  <div className="session-form-row" key={field.id}>
                    <Field
                      id={`run-start-${index}`}
                      label={`${t("start")} ${index + 1}`}
                      error={Boolean(errors.sessions?.[index]?.starts_at)}
                    >
                      <input
                        id={`run-start-${index}`}
                        type="datetime-local"
                        {...register(`sessions.${index}.starts_at`)}
                      />
                    </Field>
                    <Field
                      id={`run-end-${index}`}
                      label={`${t("end")} ${index + 1}`}
                      error={Boolean(errors.sessions?.[index]?.ends_at)}
                    >
                      <input
                        id={`run-end-${index}`}
                        type="datetime-local"
                        {...register(`sessions.${index}.ends_at`)}
                      />
                    </Field>
                    <Button
                      type="button"
                      size="icon"
                      variant="ghost"
                      aria-label={`${t("remove")} ${index + 1}`}
                      disabled={fields.length < 2}
                      onClick={() => {
                        remove(index);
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
              {original && fields.length === 1 && (
                <p className="muted">{t("deleteLastRunSession")}</p>
              )}
              <Button
                type="button"
                variant="secondary"
                className="course-session-add"
                disabled={fields.length >= 60}
                onClick={() =>
                  append(
                    { starts_at: "", ends_at: "" },
                    {
                      focusName: `sessions.${fields.length}.starts_at`,
                    },
                  )
                }
              >
                {t("addSession")}
              </Button>
            </>
          ) : (
            <>
              <ol className="course-run-retained-sessions">
                {[...(original?.course_sessions ?? [])]
                  .sort(
                    (a, b) =>
                      compareScheduleInstants(a.starts_at, b.starts_at) ?? 0,
                  )
                  .map((slot) => (
                    <li key={slot.id}>
                      <time dateTime={slot.starts_at}>
                        {dateTime(slot.starts_at, i18n.language, zone)}
                      </time>
                      {" – "}
                      <time dateTime={slot.ends_at}>
                        {dateTime(slot.ends_at, i18n.language, zone)}
                      </time>
                    </li>
                  ))}
              </ol>
              {scheduleCandidates.length > 0 && (
                <div className="form-actions">
                  {scheduleCandidates.map((candidate) => (
                    <Button
                      asChild
                      variant="secondary"
                      key={candidate.claim_id}
                    >
                      <Link to={`/changes?claim=${candidate.claim_id}&new=1`}>
                        {scheduleCandidates.length === 1
                          ? t("proposeLinkedSchedule")
                          : t("proposeLinkedScheduleFor", {
                              name: candidate.lecturer_name,
                            })}
                      </Link>
                    </Button>
                  ))}
                </div>
              )}
            </>
          )}
        </fieldset>
      </div>
      {creator && (
        <Suspense fallback={<Loading />}>
          <CourseCreatorDraftSaveBar
            snapshot={{
              run: {
                ...getValues(),
                ...creatorRunValues,
                operational_preset: getValues("operational_preset"),
                sessions: getValues("sessions"),
              },
              content: { ...content.getValues(), ...creatorContentValues },
            }}
            saver={draftSaver}
            onPendingChange={onDraftPendingChange}
            onUnconfirmedSnapshot={onUnconfirmedSnapshot}
            recovered={Boolean(creator.recovered)}
            busy={save.isPending}
            onReload={() => reloadCreator?.()}
          />
        </Suspense>
      )}
      {!original && nextStep && (
        <div className="form-actions course-step-actions">
          {step === "information" && needsContent && !creator && (
            <Button
              type="button"
              variant="secondary"
              disabled={!online || save.isPending || !topicsReady}
              onClick={content.handleSubmit((values) =>
                save.mutate({
                  kind: "template",
                  content:
                    examOverride === undefined
                      ? values
                      : { ...values, exam_required: examOverride },
                  owner: selectedOrganisationId,
                }),
              )}
            >
              {t("saveAsTemplate")}
            </Button>
          )}
          {previousStep && (
            <Button
              type="button"
              variant="secondary"
              onClick={() => goToStep(previousStep)}
            >
              {creatorText("previousStep")}
            </Button>
          )}
          <Button type="button" onClick={() => void advance()}>
            {creatorText("nextStep")}
          </Button>
        </div>
      )}
      <div
        className="course-create-step"
        id={`${stepId}-review`}
        role={original ? undefined : "group"}
        aria-labelledby={original ? undefined : `${stepId}-review-title`}
        hidden={!original && step !== "review"}
      >
        {heading("review")}
        {!original && step === "review" && (
          <>
            <dl className="course-run-retained-details">
              <div>
                <dt>{t("title")}</dt>
                <dd>
                  {selectedTemplate?.title ||
                    content.getValues("title") ||
                    t("none")}
                </dd>
              </div>
              <div>
                <dt>{t("organisation")}</dt>
                <dd>
                  {organisations.find(({ id }) => id === selectedOrganisationId)
                    ?.name ?? t("none")}
                </dd>
              </div>
              <div>
                <dt>{t("sessions")}</dt>
                <dd>
                  {creatorText("reviewSchedule", {
                    count: reviewSessions?.length ?? 0,
                    zone,
                  })}
                </dd>
              </div>
              <div>
                <dt>{t("delivery")}</dt>
                <dd>{t(legacyDelivery)}</dd>
              </div>
              <div>
                <dt>{t("examRequired")}</dt>
                <dd>{examSummary}</dd>
              </div>
            </dl>
            {reviewSessions ? (
              <details className="operations-topic-picker">
                <summary>{creatorText("reviewDates")}</summary>
                <ol>
                  {reviewSessions.map(({ starts_at, ends_at }, index) => (
                    <li key={fields[index]?.id ?? index}>
                      {dateTime(starts_at, i18n.language, zone)} –{" "}
                      {dateTime(ends_at, i18n.language, zone)}
                    </li>
                  ))}
                </ol>
              </details>
            ) : (
              <div className="form-actions">
                <Notice>
                  {editedSessionCount
                    ? t("timeInvalid")
                    : creatorText("datesRequiredToFinish")}
                </Notice>
                <Button
                  type="button"
                  variant="secondary"
                  onClick={() => goToStep("schedule")}
                >
                  {creatorText("editDates")}
                </Button>
              </div>
            )}
            <p className="muted">
              {creatorText(
                canPrepareOffer ? "offerHint" : "courseDraftDescription",
              )}
            </p>
            {canContinueToOffer && !activeOrganisation && (
              <div className="form-actions">
                <Notice>{t("offerOrganisationRequired")}</Notice>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={save.isPending}
                  onClick={() => goToStep("information")}
                >
                  {t("chooseOrganisationForOffer")}
                </Button>
              </div>
            )}
          </>
        )}
        {fixedCompanySource && (
          <label className="checkbox-label">
            <input type="checkbox" {...register("archived")} />
            {t("archive")}
          </label>
        )}
        <div
          className={
            original ? "form-actions" : "form-actions course-step-actions"
          }
        >
          {!original && previousStep && (
            <Button
              type="button"
              variant="secondary"
              onClick={() => goToStep(previousStep)}
            >
              {creatorText("previousStep")}
            </Button>
          )}
          <Button
            type="submit"
            variant={
              canContinueToOffer && activeOrganisation ? "secondary" : "default"
            }
            disabled={
              !online ||
              save.isPending ||
              draftSaver.status === "conflict" ||
              (needsContent && !topicsReady)
            }
          >
            {t(original ? "save" : "saveRunDraft")}
          </Button>
          {canContinueToOffer && (
            <Button
              type="button"
              disabled={
                !online ||
                !activeOrganisation ||
                save.isPending ||
                draftSaver.status === "conflict" ||
                (needsContent && !topicsReady)
              }
              onClick={(event) => void submitRun(true)(event)}
            >
              {t(original ? "saveAndPrepareOffer" : "saveAndSetCompensation")}
            </Button>
          )}
        </div>
      </div>
      {original &&
        !original.archived_at &&
        canPrepareOffer &&
        publicationJobs.length > 0 && (
          <section
            className="course-marketplace-state"
            aria-label={t("marketplaceStatus")}
          >
            <strong>{t("marketplaceStatus")}</strong>
            <p className="muted">
              {t(isDirty ? "saveBeforeOfferPublication" : "publishedHint")}
            </p>
            {publicationJobs.map((job) => (
              <div key={job.id} className="operations-actions">
                <Link to={`/jobs/${job.id}`}>{job.title}</Link>
                <OfferPublicationAction
                  disabled={isDirty || save.isPending}
                  jobId={job.id}
                  action={job.status === "draft" ? "published" : "draft"}
                  onChanged={() => onDone("run", undefined, original.id)}
                />
              </div>
            ))}
          </section>
        )}
      {save.isError && needsContent && templateRetained && (
        <Notice>{t("courseTemplateRetained")}</Notice>
      )}
      {save.isError && !timeError && save.error?.message !== "time" && (
        <Notice kind="error">
          {companyOnly &&
          original &&
          save.error &&
          "code" in save.error &&
          save.error.code === "PT409" ? (
            t("companyDraftStale")
          ) : creator?.saved?.from_enquiry &&
            save.error &&
            "code" in save.error &&
            save.error.code === "PT409" ? (
            <>
              {creatorText("enquirySourceConflict")}{" "}
              <Link to="/enquiries">{creatorText("backToEnquiries")}</Link>
            </>
          ) : (
            t(
              save.error?.message === "Company framework contract required"
                ? "companyFrameworkRequired"
                : save.error?.message === "course_company_locked"
                  ? "courseCompanyLocked"
                  : save.error?.message === "course_locked" ||
                      (save.error &&
                        "code" in save.error &&
                        save.error.code === "40001")
                    ? "linkedRunConflict"
                    : "error",
            )
          )}
        </Notice>
      )}
    </form>
  );
}
