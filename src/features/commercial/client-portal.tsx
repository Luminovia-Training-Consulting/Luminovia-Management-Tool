import { CompanyLmsActivation } from "../operations/company-lms-activation";
import { ResultFilter } from "../../components/result-filter";
import { SessionScroll } from "../../components/session-scroll";
import { currencyCodes } from "../../lib/currencies.ts";
import { useRequestKey } from "../../lib/request-key";
import { CompanyJobDeletions } from "../deletions/deletions";
import {
  CompanyDispatchEditor,
  CompanyDispatchSettings,
} from "../operations/company-dispatch-settings";
import { CompanyParticipantsPanel } from "../operations/company-participants";
import { CompanyLecturers } from "../operations/company-lecturers";
import { companyLecturersQuery } from "../operations/data";
import { CompanyLecturerBlocks } from "../operations/company-lecturer-blocks";
import { CompanyIntegrationPicker } from "../operations/company-integrations";
import {
  AdditionalCompanyDecisions,
  CompanyDecisionDisclosure,
} from "./company-decisions";
import { CompanyContracts } from "../operations/company-contract-trigger";
import { parseClientRequestId } from "./client-request-link";
/**
 * Organization-scoped course requests and client spending views. Membership limits available
 * organizations; publication and lecturer allocation remain separate server operations.
 */
import { useMemo, useState } from "react";
import { useDeadlineClock } from "../../lib/deadline-clock";
import { Link, useLocation, useSearchParams } from "react-router-dom";
import "../learning/i18n";
import { CoursePhaseFilter } from "../learning/course-phase-filter";
import {
  scheduledCourseSummary,
  type CoursePhaseSelection,
} from "../learning/course-phase";
import { useInternalLmsAvailabilityQuery } from "../learning/platform-lms-access";
import { useFieldArray, useForm, useWatch } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { z } from "zod";
import {
  useIsMutating,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { DateTime } from "luxon";
import { Building2, CalendarDays, Plus, Trash2, UserRound } from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { profileQuery, topicsQuery } from "../../lib/queries";
import { portalInternalEdition } from "../../lib/installation-brand";
import { db } from "../../lib/supabase";
import { resolveJobSessions } from "../jobs/session-schedule";
import { dateTime, money, validZone } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { PageNotFound } from "../../components/page-not-found";
import { LoadMore } from "../../components/load-more";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import {
  type ClientOrganisation,
  clientOrganisationsQuery,
  type ClientRequest,
  clientRequestsQuery,
  clientSpendQuery,
  companyMonthlySpendingQuery,
  commissionAccessQuery,
  commissionKeys,
} from "./commission-api";
import {
  clientRequestBudgetQuote,
  clientRequestBudgetUnits,
} from "./client-request-budget";
import { CompanySpendingChart } from "./company-spending-chart";
import { PublishClientRequest } from "./pricing";
import { acceptedFiles, uploadDocument } from "../files/api";
import { RequestBriefFields, RequestBriefPanel } from "./request-brief";
import {
  cleanRequestBrief,
  initialRequestBrief,
  validRequestBrief,
} from "./request-brief-api";
import "./platform-i18n";
import "../operations/i18n";
import "./platform.css";

/** Validate form input locally; the server independently enforces permissions, references and business-state constraints. */
const priceAmount = z.number().min(0.01).max(1_000_000).multipleOf(0.01);
const requestBatchSize = 12;
const requestBudgetCopy = {
  fixed_total: {
    amount: "requestBudgetFixedAmount",
    hint: null,
    calculation: null,
  },
  per_day: {
    amount: "requestBudgetDayAmount",
    hint: "requestBudgetDaysHint",
    calculation: "requestBudgetDayCalculation",
  },
  per_hour: {
    amount: "requestBudgetHourAmount",
    hint: "requestBudgetHoursHint",
    calculation: "requestBudgetHourCalculation",
  },
  per_teaching_unit: {
    amount: "requestBudgetUnitAmount",
    hint: "requestBudgetUnitsHint",
    calculation: "requestBudgetUnitCalculation",
  },
} as const;

const schema = z
  .object({
    organisation: z.string().uuid(),
    title: z.string().trim().min(1).max(200),
    description: z.string().max(10000),
    delivery_type: z.enum(["online", "onsite"]),
    location: z.string().max(500),
    time_zone: z.string().refine(validZone),
    own_lecturers_only: z.boolean(),
    gross_amount: z.union([z.number(), z.nan()]),
    currency: z.enum(currencyCodes),
    rate_unit: z.enum(clientRequestBudgetUnits),
    topic_ids: z.array(z.string().uuid()),
    sessions: z
      .array(
        z.object({ starts_at: z.string().min(1), ends_at: z.string().min(1) }),
      )
      .min(1)
      .max(60),
  })
  .superRefine((values, ctx) => {
    if (
      !values.own_lecturers_only &&
      !priceAmount.safeParse(values.gross_amount).success
    )
      ctx.addIssue({
        code: "custom",
        path: ["gross_amount"],
        message: "Invalid price",
      });
  });

/** Keep an active request dialog open until its server write is settled. */
function requestSaveKey(actor: string) {
  return ["client-request-create", actor] as const;
}

/** Create an organization-bound course request from local schedule/price drafts. */
function RequestForm({
  actor,
  organisations,
  selectedOrganisation,
  zone,
  onDone,
}: {
  actor: string;
  organisations: ClientOrganisation[];
  selectedOrganisation: string;
  zone: string;
  onDone: (requestId: string, organisationId: string) => void;
}) {
  const { t } = useTranslation("platform");
  const { t: common, i18n } = useTranslation();
  const online = useOnline();
  const { session } = useAuth();
  const client = useQueryClient();
  const topics = useQuery(topicsQuery);
  const [invalidSessions, setInvalidSessions] = useState(false);
  const [brief, setBrief] = useState(initialRequestBrief);
  const [material, setMaterial] = useState<{ file: File; clientId: string }>();
  const { t: briefText } = useTranslation("requestBrief");
  const retry = useRequestKey();
  const [initial] = useState(() => {
    const day = DateTime.now().setZone(zone).plus({ days: 7 });
    return {
      starts_at: day.set({ hour: 9, minute: 0 }).toFormat("yyyy-MM-dd'T'HH:mm"),
      ends_at: day.set({ hour: 15, minute: 0 }).toFormat("yyyy-MM-dd'T'HH:mm"),
    };
  });
  const form = useForm<z.infer<typeof schema>>({
    resolver: zodResolver(schema),
    defaultValues: {
      organisation: organisations.some(({ id }) => id === selectedOrganisation)
        ? selectedOrganisation
        : organisations.length === 1
          ? organisations[0].id
          : "",
      title: "",
      description: "",
      delivery_type: "online",
      location: "",
      time_zone: zone,
      own_lecturers_only: false,
      gross_amount: Number.NaN,
      currency: "EUR",
      rate_unit: "fixed_total",
      topic_ids: [],
      sessions: [initial],
    },
  });
  const organisationId = useWatch({
    control: form.control,
    name: "organisation",
  });
  const internalOnly = useWatch({
    control: form.control,
    name: "own_lecturers_only",
  });
  const [amount, currency, rateUnit, sessionDrafts, timeZone] = useWatch({
    control: form.control,
    name: ["gross_amount", "currency", "rate_unit", "sessions", "time_zone"],
  });
  const budgetQuote = internalOnly
    ? null
    : clientRequestBudgetQuote(
        amount,
        rateUnit,
        rateUnit === "fixed_total"
          ? null
          : resolveJobSessions(sessionDrafts, timeZone),
        timeZone,
        brief.teaching_units,
      );
  const budgetCopy = requestBudgetCopy[rateUnit];
  const roster = useQuery(companyLecturersQuery(actor, organisationId));
  const showInternalAudience = Boolean(
    !roster.isError && roster.data?.members.length,
  );
  const { t: operations } = useTranslation("operations");
  const { fields, append, remove } = useFieldArray({
    control: form.control,
    name: "sessions",
  });
  const save = useMutation({
    mutationKey: requestSaveKey(actor),
    mutationFn: async (values: z.infer<typeof schema>) => {
      requireOnline();
      setInvalidSessions(false);
      const sessions = resolveJobSessions(values.sessions, values.time_zone);
      if (!sessions) {
        setInvalidSessions(true);
        throw new Error("invalid_sessions");
      }
      const {
        organisation,
        own_lecturers_only,
        gross_amount,
        currency,
        rate_unit,
        ...rest
      } = values;
      let cleanedBrief = cleanRequestBrief(brief);
      if (
        !rest.description.trim() &&
        !cleanedBrief.instructions.trim() &&
        !cleanedBrief.required_documents.length &&
        !material
      )
        throw new Error("company_offer_content_required");
      if (!validRequestBrief(cleanedBrief, sessions))
        throw new Error("invalid_brief");
      const gross_total_amount =
        clientRequestBudgetQuote(
          gross_amount,
          rate_unit,
          sessions,
          values.time_zone,
          cleanedBrief.teaching_units,
        )?.total ?? null;
      if (!own_lecturers_only && gross_total_amount === null)
        throw new Error("invalid_budget");
      let dispatch = await checkedMutationSession(actor, session);
      // The scanner and idempotent file reservation belong to the existing
      // gateway. Only send its confirmed exact clean version with the request.
      if (material) {
        const document = await uploadDocument(material.file, {
          scope: "personal",
          kind: "material",
          clientId: material.clientId,
          expectedActor: actor,
          expectedSession: dispatch.session,
        }).catch(() => {
          throw new Error("request_material_upload_failed");
        });
        if (document.status !== "clean" || !document.current_version_id)
          throw new Error("request_material_upload_failed");
        dispatch = await checkedMutationSession(actor, dispatch.session);
        cleanedBrief = {
          ...cleanedBrief,
          documents: [
            ...cleanedBrief.documents,
            { version_id: document.current_version_id, category: "material" },
          ],
        };
      }
      const payload = {
        ...rest,
        sessions,
        ...(own_lecturers_only
          ? { own_lecturers_only }
          : { gross_amount, gross_total_amount, currency, rate_unit }),
      };
      const signature = JSON.stringify([organisation, payload, cleanedBrief]);
      const retryId = retry.forInput(signature);
      const { data, error } = await dispatch.client
        .rpc("create_client_request_with_brief", {
          p_organisation_id: organisation,
          p_payload: payload,
          p_brief: cleanedBrief,
          p_client_id: retryId,
        })
        .setHeader("Authorization", `Bearer ${dispatch.session.access_token}`);
      const requestId = parseClientRequestId(data);
      if (error || !requestId) throw error ?? new Error("unconfirmed");
      return requestId;
    },
    onSuccess: () => {
      // The exact receipt opens immediately. Returning to the overview reloads its lists.
      void client.invalidateQueries({
        queryKey: commissionKeys.requests(actor),
        refetchType: "none",
      });
      void client.invalidateQueries({
        queryKey: commissionKeys.spend(actor),
        refetchType: "none",
      });
    },
  });
  return (
    <form
      className="platform-request-form"
      noValidate
      onSubmit={form.handleSubmit((values) =>
        save.mutate(values, {
          onSuccess: (requestId) => onDone(requestId, values.organisation),
        }),
      )}
    >
      <Field
        id="request-org"
        label={t("organisations")}
        error={Boolean(form.formState.errors.organisation)}
      >
        <select
          id="request-org"
          {...form.register("organisation", {
            onChange: () => form.setValue("own_lecturers_only", false),
          })}
          disabled={save.isPending}
        >
          {organisations.length > 1 && (
            <option value="">{t("chooseOrganisation")}</option>
          )}
          {organisations.map((org) => (
            <option key={org.id} value={org.id}>
              {org.name}
            </option>
          ))}
        </select>
      </Field>
      {roster.isSuccess && (
        <>
          <label className="checkbox-label">
            <input
              type="checkbox"
              role="switch"
              {...form.register("own_lecturers_only")}
              disabled={save.isPending || !showInternalAudience}
            />
            {operations("companyLecturersOnly")}
          </label>
          {!showInternalAudience && (
            <p className="muted commercial-small">
              {operations("companyLecturerEmpty")}
            </p>
          )}
          {internalOnly && <p>{t("internalStaffing")}</p>}
        </>
      )}
      <Field
        id="request-title"
        label={common("title")}
        error={Boolean(form.formState.errors.title)}
      >
        <input
          id="request-title"
          maxLength={200}
          {...form.register("title")}
          disabled={save.isPending}
        />
      </Field>
      <Field
        id="request-description"
        label={common("description")}
        hint={t("requestContentHint")}
        error={Boolean(form.formState.errors.description)}
      >
        <textarea
          id="request-description"
          rows={3}
          maxLength={10000}
          {...form.register("description")}
          disabled={save.isPending}
        />
      </Field>
      <div className="form-row">
        <Field id="request-delivery" label={common("delivery")}>
          <select
            id="request-delivery"
            {...form.register("delivery_type")}
            disabled={save.isPending}
          >
            <option value="online">{common("online")}</option>
            <option value="onsite">{common("onsite")}</option>
          </select>
        </Field>
        <Field
          id="request-location"
          label={t("location")}
          error={Boolean(form.formState.errors.location)}
        >
          <input
            id="request-location"
            {...form.register("location")}
            disabled={save.isPending}
          />
        </Field>
        <Field
          id="request-zone"
          label={common("timezone")}
          error={Boolean(form.formState.errors.time_zone)}
        >
          <input
            id="request-zone"
            {...form.register("time_zone")}
            disabled={save.isPending}
          />
        </Field>
      </div>
      <fieldset className="platform-sessions">
        <legend>{common("sessions")}</legend>

        <SessionScroll label={common("sessions")}>
          {fields.map((field, index) => (
            <div className="session-form-row" key={field.id}>
              <Field
                id={`request-start-${index}`}
                label={`${common("start")} ${index + 1}`}
                error={Boolean(
                  form.formState.errors.sessions?.[index]?.starts_at,
                )}
              >
                <input
                  id={`request-start-${index}`}
                  type="datetime-local"
                  {...form.register(`sessions.${index}.starts_at`)}
                  disabled={save.isPending}
                />
              </Field>
              <Field
                id={`request-end-${index}`}
                label={`${common("end")} ${index + 1}`}
                error={Boolean(
                  form.formState.errors.sessions?.[index]?.ends_at,
                )}
              >
                <input
                  id={`request-end-${index}`}
                  type="datetime-local"
                  {...form.register(`sessions.${index}.ends_at`)}
                  disabled={save.isPending}
                />
              </Field>
              <Button
                type="button"
                variant="ghost"
                size="icon"
                aria-label={`${common("remove")} ${index + 1}`}
                disabled={fields.length === 1 || save.isPending}
                onClick={() => remove(index)}
              >
                <Trash2 size={17} />
              </Button>
            </div>
          ))}
        </SessionScroll>
        <Button
          type="button"
          variant="secondary"
          disabled={fields.length >= 60 || save.isPending}
          onClick={() => append({ starts_at: "", ends_at: "" })}
        >
          <Plus size={16} />
          {t("addSession")}
        </Button>
      </fieldset>
      {topics.isError ? (
        <ErrorState retry={() => void topics.refetch()} />
      ) : (
        <fieldset className="platform-topics">
          <legend>{common("topic")}</legend>
          {topics.data?.map((topic) => (
            <label key={topic.id} className="checkbox-label">
              <input
                type="checkbox"
                value={topic.id}
                {...form.register("topic_ids")}
                disabled={save.isPending}
              />
              {i18n.language.startsWith("de") ? topic.label_de : topic.label_en}
            </label>
          ))}
        </fieldset>
      )}
      <RequestBriefFields
        value={brief}
        onChange={setBrief}
        disabled={save.isPending}
      />
      <Field
        id="request-teaching-material"
        label={t("requestTeachingMaterial")}
      >
        <input
          id="request-teaching-material"
          type="file"
          accept={acceptedFiles}
          disabled={save.isPending}
          onChange={(event) => {
            const file = event.currentTarget.files?.[0];
            setMaterial(
              file ? { file, clientId: crypto.randomUUID() } : undefined,
            );
          }}
        />
      </Field>
      {!internalOnly && (
        <fieldset className="platform-request-budget">
          <legend>{t("requestBudget")}</legend>
          <div className="form-row">
            <Field id="request-unit" label={t("requestBudgetUnit")}>
              <select
                id="request-unit"
                {...form.register("rate_unit")}
                disabled={save.isPending}
              >
                {clientRequestBudgetUnits.map((unit) => (
                  <option key={unit} value={unit}>
                    {unit === "fixed_total"
                      ? t("requestBudgetFixed")
                      : common(unit)}
                  </option>
                ))}
              </select>
            </Field>
            <Field
              id="request-rate"
              label={t(budgetCopy.amount)}
              error={Boolean(form.formState.errors.gross_amount)}
            >
              <input
                id="request-rate"
                type="number"
                min="0.01"
                max="1000000"
                step="0.01"
                required
                {...form.register("gross_amount", { valueAsNumber: true })}
                disabled={save.isPending}
              />
            </Field>
            <Field id="request-currency" label={common("currency")}>
              <select
                id="request-currency"
                {...form.register("currency")}
                disabled={save.isPending}
              >
                {currencyCodes.map((code) => (
                  <option key={code} value={code}>
                    {code}
                  </option>
                ))}
              </select>
            </Field>
          </div>
          {budgetCopy.hint && (
            <p className="muted commercial-small">{t(budgetCopy.hint)}</p>
          )}
          <output
            className="platform-request-budget-total"
            htmlFor="request-rate request-unit request-currency"
          >
            {budgetQuote ? (
              <>
                <span>{t("requestBudgetTotal")}</span>
                <strong>
                  {money(budgetQuote.total, currency, i18n.language)}
                </strong>
                {budgetCopy.calculation && (
                  <small>
                    {t(budgetCopy.calculation, {
                      count: budgetQuote.quantity,
                      hours: new Intl.NumberFormat(i18n.language, {
                        maximumFractionDigits: 3,
                      }).format(budgetQuote.quantity),
                      rate: money(amount, currency, i18n.language),
                    })}
                  </small>
                )}
              </>
            ) : (
              <span className="muted">{t("requestBudgetPreviewPending")}</span>
            )}
          </output>
        </fieldset>
      )}
      <div className="form-actions">
        <Button
          disabled={
            !online || save.isPending || topics.isPending || topics.isError
          }
        >
          {t("requestSave")}
        </Button>
      </div>
      {Object.keys(form.formState.errors).length > 0 && (
        <Notice kind="error">{common("invalidForm")}</Notice>
      )}
      {save.isError && (
        <Notice kind="error">
          {save.error.message === "invalid_brief"
            ? briefText("invalid")
            : t(
                invalidSessions
                  ? "invalidSessions"
                  : save.error.message === "invalid_budget"
                    ? "requestBudgetInvalid"
                    : save.error.message === "company_offer_content_required"
                      ? "requestSubmissionContentRequired"
                      : save.error.message === "request_material_upload_failed"
                        ? "requestMaterialUploadFailed"
                        : "requestFailed",
              )}
        </Notice>
      )}
    </form>
  );
}

/** Show confirmed request state and applicable next actions for this organization. */
function RequestCard({
  actor,
  request,
  manager,
}: {
  actor: string;
  request: ClientRequest;
  manager: boolean;
}) {
  const { t, i18n } = useTranslation("platform");
  const common = useTranslation().t;
  const online = useOnline();
  const client = useQueryClient();
  const [cancelling, setCancelling] = useState(false);
  const [publishing, setPublishing] = useState(false);
  const cancel = useMutation({
    mutationFn: async () => {
      requireOnline();
      const { error } = await db().rpc("cancel_client_request", {
        p_request_id: request.id,
      });
      if (error) throw error;
    },
    onSuccess: async () => {
      setCancelling(false);
      await Promise.all([
        client.invalidateQueries({ queryKey: commissionKeys.requests(actor) }),
        client.invalidateQueries({ queryKey: commissionKeys.spend(actor) }),
      ]);
    },
  });
  const submitted = request.status === "submitted" && !request.job_id;
  const statusKey = {
    submitted: "requestSubmitted",
    published: "requestPublished",
    assigned: "requestAssigned",
    cancelled: "requestCancelled",
  }[request.status];
  return (
    <article className="panel platform-request-card">
      <div className="commercial-card-heading">
        <div>
          <span className="eyebrow">{request.organisation_name}</span>
          <h2>{request.title}</h2>
        </div>
        <span className="badge">{t(statusKey)}</span>
      </div>
      <p className="preserve-text">{request.description}</p>
      {request.gross_total_amount === null && <p>{t("internalStaffing")}</p>}
      <dl className="commercial-facts">
        {request.gross_total_amount !== null && (
          <>
            <dt>{t("requestBudgetTotal")}</dt>
            <dd>
              <strong>
                {money(
                  Number(request.gross_total_amount),
                  request.currency,
                  i18n.language,
                )}
              </strong>
            </dd>
            {request.rate_unit !== "fixed_total" && (
              <>
                <dt>{t("requestBudgetUnit")}</dt>
                <dd>
                  {money(
                    Number(request.gross_amount),
                    request.currency,
                    i18n.language,
                  )}{" "}
                  · {common(request.rate_unit)}
                </dd>
              </>
            )}
          </>
        )}
        <dt>{common("delivery")}</dt>
        <dd>
          {common(request.delivery_type)} · {request.location}
        </dd>
      </dl>
      <SessionScroll label={common("sessions")}>
        <ol className="platform-session-list">
          {request.sessions.map((session, index) => (
            <li key={`${session.starts_at}-${index}`}>
              <CalendarDays size={16} />
              <span>
                {dateTime(session.starts_at, i18n.language, request.time_zone)}{" "}
                – {dateTime(session.ends_at, i18n.language, request.time_zone)}
                <small>{request.time_zone}</small>
              </span>
            </li>
          ))}
        </ol>
      </SessionScroll>
      <div className="platform-teacher">
        <UserRound size={18} />
        <span>
          {request.assigned_lecturers?.length || request.assigned_lecturer_name
            ? `${t("assignedTeacher")}: ${request.assigned_lecturers?.length ? request.assigned_lecturers.map((person) => person.display_name).join(", ") : request.assigned_lecturer_name}`
            : t("unassigned")}
        </span>
      </div>
      {request.job_id && (
        <Button asChild variant="secondary">
          <Link to={`/jobs/${request.job_id}`}>{t("companyOpenJob")}</Link>
        </Button>
      )}
      {!manager && request.job_id && (
        <CompanyDecisionDisclosure
          actor={actor}
          job={request.job_id}
          zone={request.time_zone}
        />
      )}
      <RequestBriefPanel actor={actor} request={request} />
      {submitted && (
        <div className="form-actions">
          {manager && (
            <Button disabled={!online} onClick={() => setPublishing(true)}>
              {t("publishRequest")}
            </Button>
          )}
          <Button
            variant="ghost"
            disabled={!online || cancel.isPending}
            onClick={() => setCancelling(true)}
          >
            {t("cancelRequest")}
          </Button>
        </div>
      )}
      <Dialog
        open={cancelling}
        onOpenChange={setCancelling}
        closeDisabled={cancel.isPending}
        title={t("cancelTitle")}
        description={t("cancelHint")}
      >
        <p>{request.title}</p>
        <div className="form-actions">
          <Button
            variant="secondary"
            onClick={() => setCancelling(false)}
            disabled={cancel.isPending}
          >
            {common("cancel")}
          </Button>
          <Button
            disabled={!online || cancel.isPending}
            onClick={() => cancel.mutate()}
          >
            {t("cancelRequest")}
          </Button>
        </div>
        {cancel.isError && <Notice kind="error">{t("requestFailed")}</Notice>}
      </Dialog>
      <Dialog
        open={publishing}
        onOpenChange={setPublishing}
        wide
        title={t("publishRequest")}
        description={t(
          request.gross_total_amount === null
            ? "internalStaffing"
            : "publishHint",
        )}
      >
        {publishing && (
          <PublishClientRequest
            actor={actor}
            request={request}
            onDone={() => setPublishing(false)}
          />
        )}
      </Dialog>
    </article>
  );
}

/** Load one company's roster only when participant management is in use. */
function CompanyParticipantDisclosure({
  actor,
  organisations,
  online,
}: {
  actor: string;
  organisations: ClientOrganisation[];
  online: boolean;
}) {
  const { t } = useTranslation("platform");
  const [open, setOpen] = useState(false);
  const [selected, setSelected] = useState("");
  const company =
    organisations.find(({ id }) => id === selected) ??
    (organisations.length === 1 ? organisations[0] : undefined);

  return (
    <details
      className="panel"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>{t("operations:lmsParticipantsLink")}</summary>
      {open && (
        <div className="section-stack">
          {!online && <Notice>{t("translation:offline")}</Notice>}
          {organisations.length > 1 && (
            <Field id="portal-participant-company" label={t("organisations")}>
              <select
                id="portal-participant-company"
                value={company?.id ?? ""}
                onChange={(event) => setSelected(event.target.value)}
              >
                <option value="">{t("chooseOrganisation")}</option>
                {organisations.map(({ id, name }) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
              </select>
            </Field>
          )}
          {company && (
            <CompanyParticipantsPanel
              key={company.id}
              actor={actor}
              organisationId={company.id}
            />
          )}
        </div>
      )}
    </details>
  );
}

/** Combine permitted client organizations, requests and the actor's spending projection. */
export function ClientPortalPage() {
  const { t, i18n } = useTranslation("platform");
  const { t: common } = useTranslation();
  const { session } = useAuth();
  const actor = session!.user.id;
  const online = useOnline();
  const { hash } = useLocation();
  const linkedCompanyContact = hash === "#company-dispatch";
  const [params, setParams] = useSearchParams();
  const hasRequestLink = params.has("request");
  const linkedRequest = parseClientRequestId(params.get("request"));
  const linkedCompany = z
    .uuid()
    .safeParse(params.get("company"))
    .data?.toLowerCase();
  const validRequestLink = Boolean(
    linkedRequest &&
    params.getAll("request").length === 1 &&
    (!params.has("company") ||
      (linkedCompany && params.getAll("company").length === 1)),
  );
  const clearRequestLink = () => {
    if (!hasRequestLink && !params.has("company")) return;
    const next = new URLSearchParams(params);
    next.delete("request");
    next.delete("company");
    setParams(next, { replace: true });
  };
  const access = useQuery(commissionAccessQuery(actor));
  const eligible = Boolean(
    access.isSuccess &&
    (access.data.can_request || access.data.can_manage_gross),
  );
  const orgs = useQuery({
    ...clientOrganisationsQuery(actor),
    enabled: eligible && (linkedCompanyContact || !hasRequestLink),
  });
  const companyMember =
    access.data?.can_request === true && !access.data.can_manage_gross;
  const lmsAvailability = useInternalLmsAvailabilityQuery(
    companyMember &&
      !hasRequestLink &&
      !linkedCompanyContact &&
      Boolean(orgs.data?.length),
  );
  const [selectedOrganisation, setOrganisation] = useState("");
  // Exact links without a company use the actor's whole permitted scope.
  const organisation =
    linkedCompany ?? (hasRequestLink ? "" : selectedOrganisation);
  const requests = useQuery({
    ...clientRequestsQuery(actor, organisation || null, linkedRequest),
    enabled:
      eligible &&
      !linkedCompanyContact &&
      (!hasRequestLink || validRequestLink),
  });
  const spend = useQuery({
    ...clientSpendQuery(actor),
    enabled: eligible && !hasRequestLink && !linkedCompanyContact,
  });
  const monthly = useQuery({
    // Keep an explicit company deep link scoped at the server. In the full
    // portal, reuse its already authorised twelve-month snapshot as filters
    // change. Background access rechecks and on-demand exports stay separate.
    ...companyMonthlySpendingQuery(actor, linkedCompany ?? null),
    enabled: Boolean(
      eligible &&
      !hasRequestLink &&
      !linkedCompanyContact &&
      access.data?.can_request &&
      !access.data?.can_manage_gross,
    ),
  });
  const monthlyRows = useMemo(() => {
    const rows = monthly.data ?? [];
    return organisation
      ? rows.filter((row) => row.organisation_id === organisation)
      : rows;
  }, [monthly.data, organisation]);
  const profile = useQuery({
    ...profileQuery(actor),
    enabled: eligible && !hasRequestLink && !linkedCompanyContact,
  });
  const [writing, setWriting] = useState(false);
  const savingRequest =
    useIsMutating({ mutationKey: requestSaveKey(actor), exact: true }) > 0;
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState("");
  const [phase, setPhase] = useState<CoursePhaseSelection>("all");
  const [requestLimit, setRequestLimit] = useState(requestBatchSize);
  const [phaseClock, setPhaseClock] = useState(Date.now);
  const now = Math.max(phaseClock, requests.dataUpdatedAt);
  const { matchingPhase, nextBoundary } = useMemo(() => {
    let nextBoundary = Infinity;
    if (hasRequestLink || phase === "all")
      return { matchingPhase: null, nextBoundary };
    const matchingPhase = new Set<string>();
    for (const request of requests.data ?? []) {
      const schedule = scheduledCourseSummary(request.sessions, now);
      if (schedule.phase === phase) matchingPhase.add(request.id);
      nextBoundary = Math.min(nextBoundary, schedule.nextBoundary);
    }
    return { matchingPhase, nextBoundary };
  }, [hasRequestLink, phase, requests.data, now]);
  useDeadlineClock(requests.isSuccess ? nextBoundary : Infinity, setPhaseClock);
  if (isDatabasePermissionDenied(access.failureReason)) return <PageNotFound />;
  if (access.isPending) return <Loading />;
  if (access.isError) return <ErrorState retry={() => void access.refetch()} />;
  if (!eligible) return <PageNotFound />;
  if (linkedCompanyContact) {
    const contactCompany = orgs.isSuccess
      ? orgs.data.find(({ id }) => id === linkedCompany)
      : undefined;
    return (
      <>
        <PageHeading
          title={contactCompany?.name ?? t("clientPortal")}
          action={
            <Button asChild variant="secondary">
              <Link to="/client">{t("clientPortal")}</Link>
            </Button>
          }
        />
        {orgs.isError ? (
          <ErrorState retry={() => void orgs.refetch()} />
        ) : orgs.isPending ? (
          <Loading />
        ) : contactCompany ? (
          <section id="company-dispatch" className="panel">
            <CompanyDispatchEditor
              key={`${actor}:${contactCompany.id}`}
              actor={actor}
              organisationId={contactCompany.id}
            />
          </section>
        ) : (
          <Notice>{t("linkedCompanyContactUnavailable")}</Notice>
        )}
      </>
    );
  }
  if (hasRequestLink) {
    const request = requests.data?.find((row) => row.id === linkedRequest);
    return (
      <>
        <PageHeading
          title={t("clientPortal")}
          action={
            <Button
              type="button"
              variant="secondary"
              onClick={clearRequestLink}
            >
              {t("showAllRequests")}
            </Button>
          }
        />
        {!validRequestLink ? (
          <Notice>{t("linkedRequestUnavailable")}</Notice>
        ) : requests.isError ? (
          <ErrorState retry={() => void requests.refetch()} />
        ) : requests.isPending ? (
          <Loading />
        ) : request ? (
          <RequestCard
            key={request.id}
            actor={actor}
            request={request}
            manager={access.data.can_manage_gross}
          />
        ) : (
          <Notice>{t("linkedRequestUnavailable")}</Notice>
        )}
      </>
    );
  }
  const needle = search.toLocaleLowerCase(i18n.language);
  const filtered =
    requests.data?.filter(
      (row) =>
        (!status || row.status === status) &&
        (!matchingPhase || matchingPhase.has(row.id)) &&
        `${row.title} ${row.organisation_name} ${row.assigned_lecturer_name ?? ""} ${row.assigned_lecturers?.map((person) => person.display_name).join(" ") ?? ""}`
          .toLocaleLowerCase(i18n.language)
          .includes(needle),
    ) ?? [];
  const shown = Math.min(requestLimit, filtered.length);
  const statusOptions = [
    ["submitted", "requestSubmitted"],
    ["published", "requestPublished"],
    ["assigned", "requestAssigned"],
    ["cancelled", "requestCancelled"],
  ];
  const courseImportParams = new URLSearchParams({ courseJson: "import" });
  if (orgs.data?.some(({ id }) => id === organisation))
    courseImportParams.set("company", organisation);
  const requestJobs = requests.isSuccess
    ? requests.data.flatMap(({ job_id }) => (job_id ? [job_id] : []))
    : requests.isPending
      ? null
      : [];
  const visibleCompanies =
    orgs.data?.filter((org) => !organisation || org.id === organisation) ?? [];
  return (
    <>
      <PageHeading
        title={t("clientPortal")}
        description={t("clientIntro")}
        action={
          <Button
            disabled={!online || !orgs.data?.length}
            onClick={() => setWriting(true)}
          >
            <Plus size={17} />
            {t("newRequest")}
          </Button>
        }
      />
      <div className="page-actions">
        {access.data.can_request && (
          <Button asChild variant="secondary">
            <Link to="/courses?tab=templates">
              {t("operations:openTemplateLibrary")}
            </Link>
          </Button>
        )}
        <Button asChild variant="secondary">
          <Link to="/courses">{common("myCourses")}</Link>
        </Button>
        {access.data.can_request && online && Boolean(orgs.data?.length) && (
          <Button asChild variant="secondary">
            <Link to={`/courses?${courseImportParams}`}>
              {t("importCompanyCourse")}
            </Link>
          </Button>
        )}
        {access.data.can_request && (
          <Button asChild variant="secondary">
            <Link to="/changes">{common("assignmentChanges")}</Link>
          </Button>
        )}
        <Button asChild variant="secondary">
          <Link
            to={
              access.data.can_manage_gross
                ? "/admin/finance"
                : "/client/finance/analytics"
            }
          >
            {common(
              access.data.can_manage_gross ? "platformFinance" : "analytics",
            )}
          </Link>
        </Button>
      </div>
      {orgs.isError ? (
        <ErrorState retry={() => void orgs.refetch()} />
      ) : orgs.isPending ? (
        <Loading />
      ) : (
        <>
          <section
            className="company-request-list"
            aria-labelledby="client-requests-heading"
          >
            <h2 id="client-requests-heading">{t("companyRequestsHeading")}</h2>
            <div className="result-tools company-request-tools">
              <Field id="client-search" label={t("searchRequests")}>
                <input
                  id="client-search"
                  type="search"
                  value={search}
                  onChange={(event) => {
                    setSearch(event.target.value);
                    setRequestLimit(requestBatchSize);
                  }}
                />
              </Field>
              <ResultFilter
                label={t("companyRequestFilters")}
                activeCount={
                  Number(Boolean(organisation)) +
                  Number(phase !== "all") +
                  Number(Boolean(status))
                }
              >
                <div className="platform-filters">
                  <Field id="client-organisation" label={t("organisations")}>
                    <select
                      id="client-organisation"
                      value={organisation}
                      onChange={(event) => {
                        setOrganisation(event.target.value);
                        clearRequestLink();
                        setRequestLimit(requestBatchSize);
                      }}
                    >
                      <option value="">{t("allOrganisations")}</option>
                      {orgs.data.map((org) => (
                        <option key={org.id} value={org.id}>
                          {org.name}
                        </option>
                      ))}
                    </select>
                  </Field>
                  <CoursePhaseFilter
                    id="client-request-phase"
                    value={phase}
                    onChange={(value) => {
                      setPhase(value);
                      setRequestLimit(requestBatchSize);
                    }}
                    requested
                  />
                  <Field id="client-status" label={t("requestStatus")}>
                    <select
                      id="client-status"
                      value={status}
                      onChange={(event) => {
                        setStatus(event.target.value);
                        setRequestLimit(requestBatchSize);
                      }}
                    >
                      <option value="">{t("allStatuses")}</option>
                      {statusOptions.map(([value, label]) => (
                        <option key={value} value={value}>
                          {t(label)}
                        </option>
                      ))}
                    </select>
                  </Field>
                </div>
              </ResultFilter>
            </div>
            {requests.isError ? (
              <ErrorState retry={() => void requests.refetch()} />
            ) : requests.isPending ? (
              <Loading />
            ) : filtered.length ? (
              <div className="stack">
                <div className="commercial-contract-grid">
                  {filtered.slice(0, shown).map((request) => (
                    <RequestCard
                      key={request.id}
                      actor={actor}
                      request={request}
                      manager={access.data.can_manage_gross}
                    />
                  ))}
                </div>
                {shown < filtered.length && (
                  <LoadMore
                    pageKey={shown}
                    onLoad={() => setRequestLimit(shown + requestBatchSize)}
                  >
                    {t("moreCompanyRequests")}
                  </LoadMore>
                )}
                {filtered.length > requestBatchSize && (
                  <p className="muted" role="status">
                    {t("visibleCompanyRequests", {
                      shown,
                      total: filtered.length,
                    })}
                  </p>
                )}
              </div>
            ) : (
              <div className="panel commercial-empty">
                <Building2 size={34} />
                <p>{orgs.data.length ? t("noRequests") : t("noMembership")}</p>
              </div>
            )}
          </section>
          {spend.isError && <ErrorState retry={() => void spend.refetch()} />}
          {spend.isPending && <Loading />}
          <div className="platform-spend-grid">
            {spend.isSuccess &&
              spend.data
                .filter(
                  (row) =>
                    !organisation || row.organisation_id === organisation,
                )
                .map((row) => (
                  <section
                    className="panel platform-spend-card"
                    key={`${row.organisation_id}-${row.currency}`}
                  >
                    <span className="eyebrow">
                      {row.organisation_name} · {row.currency}
                    </span>
                    <dl>
                      <dt>{t("requestVolume")}</dt>
                      <dd>
                        {money(
                          Number(row.gross_total_amount),
                          row.currency,
                          i18n.language,
                        )}
                      </dd>
                      <dt>{t("confirmedSpend")}</dt>
                      <dd>
                        {money(
                          Number(row.gross_assigned_amount),
                          row.currency,
                          i18n.language,
                        )}
                      </dd>
                    </dl>
                    <p className="muted commercial-small">
                      {t("teachers")}:{" "}
                      {row.teachers
                        .map((person) => person.display_name)
                        .join(", ") || "—"}
                    </p>
                  </section>
                ))}
          </div>
          {monthly.isEnabled && monthly.isError && (
            <ErrorState retry={() => void monthly.refetch()} />
          )}
          {monthly.isEnabled && monthly.isSuccess && (
            <CompanySpendingChart
              rows={monthlyRows}
              exportLink={{
                pathname: "/client/finance/exports",
                search: organisation
                  ? new URLSearchParams({ company: organisation }).toString()
                  : "",
                hash: "#company-spending",
              }}
            />
          )}
          <div className="section-stack company-operation-sections">
            {visibleCompanies.map((org) => (
              <CompanyContracts
                key={`${actor}:${org.id}`}
                actor={actor}
                organisationId={org.id}
                organisationName={org.name}
                archived={false}
                showOrganisationName={orgs.data.length > 1}
              />
            ))}
            {companyMember &&
              visibleCompanies.map((org) => (
                <CompanyLmsActivation
                  key={org.id}
                  actor={actor}
                  organisationId={org.id}
                  name={org.name}
                  tools={{ participants: true }}
                />
              ))}
            <CompanyDispatchSettings actor={actor} organisations={orgs.data} />
            <CompanyLecturerBlocks actor={actor} organisations={orgs.data} />
            <CompanyLecturers actor={actor} organisations={orgs.data} />
            {companyMember && (
              <CompanyIntegrationPicker
                actor={actor}
                organisations={orgs.data}
                zone={profile.data?.time_zone ?? "Europe/Berlin"}
              />
            )}
            {companyMember &&
              (!portalInternalEdition || lmsAvailability.data === true) &&
              visibleCompanies.length > 0 && (
                <CompanyParticipantDisclosure
                  key={actor}
                  actor={actor}
                  organisations={visibleCompanies}
                  online={online}
                />
              )}
          </div>
        </>
      )}
      {!access.data.can_manage_gross && (
        <AdditionalCompanyDecisions
          actor={actor}
          organisationId={organisation || null}
          excludedJobs={requestJobs}
          zone={profile.data?.time_zone ?? "Europe/Berlin"}
        />
      )}
      <CompanyJobDeletions />
      <Dialog
        open={writing}
        onOpenChange={setWriting}
        closeDisabled={savingRequest}
        wide
        title={t("newRequest")}
        description={t("requestHint")}
      >
        {writing && orgs.data && (
          <RequestForm
            actor={actor}
            organisations={orgs.data}
            selectedOrganisation={organisation}
            zone={profile.data?.time_zone ?? "Europe/Berlin"}
            onDone={(requestId, organisationId) => {
              setWriting(false);
              setParams({ company: organisationId, request: requestId });
            }}
          />
        )}
      </Dialog>
    </>
  );
}
