/**
 * Gross-price/share editor, local compensation preview and client-request publication. The
 * preview explains cent rounding; PostgreSQL owns binding prices, version checks and accepted
 * snapshots.
 */
import { lazy, Suspense, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useAuth } from "../auth/auth-context";
import type { Job } from "../../lib/types";
import { db } from "../../lib/supabase";
import { InternalCoursePrice } from "./internal-course-prices";
import { lifecycleQuery } from "../jobs/lifecycle-api";
import { money } from "../../lib/dates";
import { portalInternalEdition } from "../../lib/installation-brand";
import { requireOnline, useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import {
  type ClientRequest,
  type CommissionAccess,
  commissionAccessQuery,
  commissionKeys,
  authoredPlatformShareDefault,
  type CommissionRecord,
  commissionReportJobQuery,
  fixedDailyPlatformSplit,
  offerPolicyQuery,
  parseCourseCommission,
  revenueTotals,
  splitFee,
} from "./commission-api";
import {
  countTeachingDays,
  rateTotalAtSavedQuantity,
  scheduledRateQuote,
} from "./scheduled-rate";
import { trainingOfferCompensationKey } from "./training-commercial-api";
import { templateTeachingUnitMinutes } from "../operations/course-building-block-schema";
import "./platform-i18n";
import "./platform.css";

const TrainingCompensationPanel = lazy(() =>
  import("./training-commercial").then((module) => ({
    default: module.TrainingCompensationPanel,
  })),
);

const maximumGross = 9_999_999_999.99;

/** An indicative default only; selecting a lecturer resolves their current server quote. */
export function RoleFeePreview({
  gross,
  grossRate,
  currency,
  access,
  platformPercent,
  fixedSplit,
  grossLabel,
}: {
  gross: number;
  grossRate?: number;
  currency: string;
  access: CommissionAccess | undefined;
  platformPercent?: number | null;
  fixedSplit?: ReturnType<typeof splitFee>;
  grossLabel?: string;
}) {
  const { t, i18n } = useTranslation("platform");
  const de = i18n.language.startsWith("de"),
    regularPercent = access?.regular_lecturer_percent ?? 50,
    seniorPercent = access?.senior_lecturer_percent ?? 50;
  if (!Number.isFinite(gross) || gross < 0) return null;
  if (
    !access?.can_manage_gross &&
    !(
      access?.can_manage_own_course_pricing &&
      (platformPercent != null || fixedSplit)
    )
  )
    return null;
  if (fixedSplit) {
    return (
      <section>
        <h3>{t("courseCommissionPreview")}</h3>
        <FeeSplitAmounts
          {...fixedSplit}
          currency={currency}
          grossLabel={grossLabel}
          label={t("pricePreview")}
        />
      </section>
    );
  }
  if (platformPercent != null) {
    if (!Number.isFinite(platformPercent)) return null;
    const lecturerPercent = 100 - platformPercent;
    return (
      <section>
        <h3>{t("courseCommissionPreview")}</h3>
        {grossRate !== undefined && grossRate !== gross && (
          <FeeSplitPreview
            gross={grossRate}
            grossLabel={t("grossRate")}
            percent={lecturerPercent}
            currency={currency}
          />
        )}
        <FeeSplitPreview
          gross={gross}
          grossLabel={grossLabel}
          percent={lecturerPercent}
          currency={currency}
        />
      </section>
    );
  }
  const defaults =
    regularPercent === seniorPercent
      ? [
          {
            label: de
              ? "Dozent:in und Senior-Dozent:in"
              : "Lecturer and senior lecturer",
            percent: regularPercent,
          },
        ]
      : [
          { label: de ? "Dozent:in" : "Lecturer", percent: regularPercent },
          {
            label: de ? "Senior-Dozent:in" : "Senior lecturer",
            percent: seniorPercent,
          },
        ];
  return (
    <section className="platform-role-preview">
      <h3>{de ? "Vergütungsaufteilung" : "Compensation split"}</h3>
      {defaults.map(({ label, percent }) => (
        <div key={label} className="platform-role-allocation">
          <h4>
            {label} {de ? "– Standardanteil" : "— default share"} (
            {percent.toLocaleString(i18n.language, {
              maximumFractionDigits: 2,
            })}{" "}
            %)
          </h4>
          <FeeSplitPreview
            gross={gross}
            grossLabel={grossLabel}
            percent={percent}
            currency={currency}
          />
        </div>
      ))}
      <p className="muted">
        {de
          ? "Die Standardanteile werden beim Veröffentlichen im Angebot gespeichert. Individuelle Prozentsätze oder Tagessätze werden im Dozentenprofil gepflegt; angenommene Honorare bleiben unverändert."
          : "Default shares are captured when an offer is published. Individual percentages or daily rates are maintained on the lecturer profile; accepted compensation remains unchanged."}
      </p>
    </section>
  );
}

/** Explain local cent allocation without presenting it as a binding server snapshot. */
function FeeSplitPreview({
  gross,
  percent,
  currency,
  grossLabel,
}: {
  gross: number;
  percent: number;
  currency: string;
  grossLabel?: string;
}) {
  const { t } = useTranslation("platform");
  if (
    !Number.isFinite(gross) ||
    !Number.isFinite(percent) ||
    gross < 0 ||
    gross > maximumGross ||
    percent < 0 ||
    percent > 100
  )
    return null;
  return (
    <FeeSplitAmounts
      {...splitFee(gross, percent)}
      currency={currency}
      grossLabel={grossLabel}
      label={t("pricePreview")}
    />
  );
}

function FeeSplitAmounts({
  gross,
  lecturer,
  platform,
  currency,
  grossLabel,
  label,
}: ReturnType<typeof splitFee> & {
  currency: string;
  grossLabel?: string;
  label: string;
}) {
  const { t, i18n } = useTranslation("platform");
  return (
    <div className="platform-split" role="group" aria-label={label}>
      <div>
        <span>{grossLabel ?? t("grossTotal")}</span>
        <strong>{money(gross, currency, i18n.language)}</strong>
      </div>
      <div>
        <span>{t("lecturerShare")}</span>
        <strong>{money(lecturer, currency, i18n.language)}</strong>
      </div>
      <div>
        <span>{t("platformShare")}</span>
        <strong>{money(platform, currency, i18n.language)}</strong>
      </div>
    </div>
  );
}

function RecordedFee({
  record,
  label,
  grossLabel,
}: {
  record: CommissionRecord;
  label: string;
  grossLabel?: string;
}) {
  const { t, i18n } = useTranslation("platform");
  if (
    record.pricing_model === "commission" &&
    record.gross_total_amount !== null &&
    record.platform_total_amount !== null
  )
    return (
      <FeeSplitAmounts
        gross={Number(record.gross_total_amount)}
        lecturer={Number(record.lecturer_net_total_amount)}
        platform={Number(record.platform_total_amount)}
        currency={record.currency}
        grossLabel={grossLabel}
        label={label}
      />
    );
  return (
    <p>
      {t("netTotal")}{" "}
      <strong>
        {money(
          record.lecturer_net_total_amount,
          record.currency,
          i18n.language,
        )}
      </strong>
    </p>
  );
}

/** Each accepted position retains its own original-currency financial snapshot. */
function ConfirmedFees({
  claims,
  perPosition,
}: {
  claims: CommissionRecord[];
  perPosition: boolean;
}) {
  const { t } = useTranslation("platform");
  return (
    <>
      {claims.length > 1 &&
        revenueTotals(claims)
          .filter(({ unknown, count }) => !unknown && count > 1)
          .map(({ currency, accepted, lecturer, platform }) => (
            <FeeSplitAmounts
              key={currency}
              gross={accepted}
              lecturer={lecturer}
              platform={platform}
              currency={currency}
              grossLabel={t("confirmedGrossTotal")}
              label={t("confirmedGrossTotal")}
            />
          ))}
      {claims.map((claim) => (
        <section key={claim.claim_id}>
          <h3>{claim.lecturer_name || t("confirmedPosition")}</h3>
          <RecordedFee
            record={claim}
            label={t("confirmedPosition")}
            grossLabel={perPosition ? t("grossPositionTotal") : undefined}
          />
        </section>
      ))}
      {claims.some(({ pricing_model }) => pricing_model === "legacy_net") && (
        <p className="muted">{t("legacyPricing")}</p>
      )}
    </>
  );
}

export function CourseCommissionField({
  id,
  value,
  onChange,
  disabled,
  required,
  netWhenBlank,
  defaultShare,
}: {
  id: string;
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  required?: boolean;
  netWhenBlank?: boolean;
  defaultShare?: number;
}) {
  const { t } = useTranslation("platform");
  return (
    <Field
      id={id}
      label={t("courseCommission")}
      hint={
        defaultShare !== undefined
          ? t("courseCommissionDefault", { percent: defaultShare })
          : t(
              required
                ? "courseCommissionRequired"
                : netWhenBlank
                  ? "courseCommissionNetHint"
                  : "courseCommissionHint",
            )
      }
      error={Number.isNaN(parseCourseCommission(value))}
    >
      <input
        id={id}
        type="number"
        min="0"
        max="100"
        step="0.01"
        required={required}
        value={value}
        placeholder={
          defaultShare === undefined ? undefined : String(defaultShare)
        }
        onChange={(event) => onChange(event.target.value)}
        disabled={disabled}
      />
    </Field>
  );
}

export function CourseShareModeField({
  id,
  daily,
  fixed,
  onFixed,
  enableDaily,
  disabled,
  onChange,
}: {
  id: string;
  daily: boolean;
  fixed?: boolean;
  onFixed?: (fixed: boolean) => void;
  enableDaily: boolean;
  disabled?: boolean;
  onChange: (daily: boolean) => void;
}) {
  const { t } = useTranslation("platform");
  return (
    <Field id={id} label={t("courseShareMode")}>
      <select
        id={id}
        value={fixed ? "fixed" : daily ? "daily" : "percent"}
        disabled={disabled}
        onChange={(event) => {
          onFixed?.(event.target.value === "fixed");
          onChange(event.target.value === "daily");
        }}
      >
        <option value="percent">{t("courseSharePercentMode")}</option>
        {onFixed && <option value="fixed">{t("courseShareFixedMode")}</option>}
        <option value="daily" disabled={!enableDaily}>
          {t("courseShareDailyMode")}
        </option>
      </select>
    </Field>
  );
}

function parseGrossInput(value: string) {
  const amount = Number(value);
  return /^\d+(?:\.\d{1,2})?$/.test(value) && amount <= maximumGross
    ? amount
    : Number.NaN;
}

/** Edit only price/share fields permitted by current capabilities and offer state. */
function EditPrice({
  actor,
  job,
  record,
  access,
  platformPercentOverride,
  recordedDailyShare,
  recordedFixedShare,
  onDone,
}: {
  actor: string;
  job: Job;
  record:
    Pick<CommissionRecord, "gross_amount" | "gross_total_amount"> | undefined;
  access: CommissionAccess;
  platformPercentOverride?: number | null;
  recordedDailyShare?: number | null;
  recordedFixedShare?: number | null;
  onDone: () => void;
}) {
  const { t, i18n } = useTranslation("platform");
  const online = useOnline();
  const client = useQueryClient();
  const rateUnit = job.rate_unit;
  const fixedTotal = rateUnit === "fixed_total";
  const grossLabel =
    (job.capacity ?? 1) > 1 ? t("grossPositionTotal") : undefined;
  const [amount, setAmount] = useState(String(record?.gross_amount ?? ""));
  const [total, setTotal] = useState(String(record?.gross_total_amount ?? ""));
  const [commission, setCommission] = useState(
    String(platformPercentOverride ?? ""),
  );
  const [useDailyShare, setUseDailyShare] = useState(
    recordedDailyShare != null,
  );
  const [enteredDailyShare, setEnteredDailyShare] = useState(
    String(recordedDailyShare ?? ""),
  );
  const [useFixedShare, setUseFixedShare] = useState(
    recordedFixedShare != null,
  );
  const [enteredFixedShare, setEnteredFixedShare] = useState(
    String(recordedFixedShare ?? ""),
  );
  const grossRate = parseGrossInput(fixedTotal ? total : amount);
  const savedRate = Number(record?.gross_amount);
  const savedTotal = Number(record?.gross_total_amount);
  const rateTotal = fixedTotal
    ? null
    : savedRate > 0 && savedTotal > 0
      ? rateTotalAtSavedQuantity(grossRate, savedRate, savedTotal)
      : scheduledRateQuote(
          grossRate,
          rateUnit,
          job.job_sessions,
          job.time_zone,
          templateTeachingUnitMinutes,
        )?.total;
  // Changing the share leaves the saved unit price and gross total intact. When
  // changing a unit price, reuse the saved quantity before considering the schedule.
  const grossTotal = fixedTotal ? grossRate : (rateTotal ?? Number.NaN);
  const percent = parseCourseCommission(commission);
  const dailyShareAmount = parseGrossInput(enteredDailyShare);
  const teachingDays = countTeachingDays(job.job_sessions, job.time_zone);
  const fixedPlatform = parseGrossInput(enteredFixedShare);
  const fixedPlatformCents = Math.round(fixedPlatform * 100);
  const grossCents = Math.round(grossTotal * 100);
  const hasFixedRule = useDailyShare || useFixedShare;
  const fixedSplit = useFixedShare
    ? fixedPlatformCents >= 0 && fixedPlatformCents <= grossCents
      ? {
          gross: grossTotal,
          platform: fixedPlatform,
          lecturer: (grossCents - fixedPlatformCents) / 100,
        }
      : null
    : useDailyShare
      ? fixedDailyPlatformSplit(grossTotal, dailyShareAmount, teachingDays)
      : null;
  const requiresPercent =
    !access.can_manage_gross ||
    recordedDailyShare != null ||
    recordedFixedShare != null;
  const validPrice =
    grossRate > 0 && grossTotal > 0 && grossTotal <= maximumGross;
  const valid =
    validPrice &&
    (hasFixedRule
      ? portalInternalEdition && fixedSplit !== null
      : !Number.isNaN(percent) && (!requiresPercent || percent !== null));
  const save = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (!valid) throw new Error("invalid_price");
      const price = {
        p_job_id: job.id,
        p_gross_amount: grossRate,
        p_gross_total_amount: grossTotal,
      };
      const { error } = useFixedShare
        ? await db().rpc("set_job_commission_fixed_total", {
            ...price,
            p_platform_share_fixed_total: fixedPlatform,
          })
        : useDailyShare
          ? await db().rpc("set_job_commission_daily", {
              ...price,
              p_platform_share_per_teaching_day: dailyShareAmount,
            })
          : await db().rpc("set_job_commission", {
              ...price,
              p_platform_percent: percent,
            });
      if (error) throw error;
    },
    onSuccess: () => {
      void Promise.all([
        client.invalidateQueries({ queryKey: ["jobs"] }),
        client.invalidateQueries({ queryKey: ["job-board"] }),
        client.invalidateQueries({
          queryKey: ["job-lifecycle", actor, job.id],
        }),
        client.invalidateQueries({
          queryKey: ["commission-offer-policy", actor, job.id],
        }),
        client.invalidateQueries({
          queryKey: trainingOfferCompensationKey(actor, job.id),
        }),
        client.invalidateQueries({ queryKey: commissionKeys.report(actor) }),
        client.invalidateQueries({ queryKey: commissionKeys.requests(actor) }),
      ]);
      onDone();
    },
  });
  const dailyShareIssue = !teachingDays
    ? "courseShareDailyMissingDays"
    : Number.isFinite(dailyShareAmount) && validPrice && !fixedSplit
      ? "courseShareDailyExceeds"
      : undefined;
  return (
    <form
      className="offer-price-edit"
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      <div className="form-row">
        {!fixedTotal && (
          <Field id="edit-gross-rate" label={t("grossRate")}>
            <input
              id="edit-gross-rate"
              type="number"
              required
              min="0.01"
              max={maximumGross}
              step="0.01"
              value={amount}
              onChange={(event) => setAmount(event.target.value)}
              disabled={save.isPending}
            />
          </Field>
        )}
        {fixedTotal && (
          <Field
            id="edit-gross-total"
            label={grossLabel ?? t("grossTotal")}
            hint={job.currency}
          >
            <input
              id="edit-gross-total"
              type="number"
              required
              min="0.01"
              max={maximumGross}
              step="0.01"
              value={total}
              onChange={(event) => setTotal(event.target.value)}
              disabled={save.isPending}
            />
          </Field>
        )}
        {portalInternalEdition && (
          <CourseShareModeField
            id="edit-course-share-mode"
            daily={useDailyShare}
            fixed={useFixedShare}
            onFixed={setUseFixedShare}
            enableDaily
            disabled={save.isPending}
            onChange={setUseDailyShare}
          />
        )}
        {useFixedShare ? (
          <Field
            id="edit-course-fixed-share"
            label={t("courseShareFixedAmount")}
            hint={t("courseShareFixedHint")}
          >
            <input
              id="edit-course-fixed-share"
              type="number"
              min="0"
              max={validPrice ? grossTotal : maximumGross}
              step="0.01"
              required
              value={enteredFixedShare}
              disabled={save.isPending}
              onChange={(event) => setEnteredFixedShare(event.target.value)}
            />
          </Field>
        ) : useDailyShare ? (
          <Field
            id="edit-course-daily-share"
            label={t("courseShareDailyAmount", { currency: job.currency })}
            hint={t(dailyShareIssue ?? "courseShareDailyHint")}
            error={Boolean(dailyShareIssue)}
          >
            <input
              id="edit-course-daily-share"
              type="number"
              required
              min="0"
              max={maximumGross}
              step="0.01"
              value={enteredDailyShare}
              onChange={(event) => setEnteredDailyShare(event.target.value)}
              disabled={save.isPending}
            />
          </Field>
        ) : (
          <CourseCommissionField
            id="edit-course-commission"
            value={commission}
            onChange={setCommission}
            required={requiresPercent}
            disabled={save.isPending}
          />
        )}
      </div>
      {!fixedTotal && Number.isFinite(grossRate) && (
        <p className="muted" aria-live="polite">
          {validPrice
            ? t("courseShareCalculatedEditTotal", {
                amount: money(grossTotal, job.currency, i18n.language),
              })
            : t("courseShareMissingEditTotal")}
        </p>
      )}
      {validPrice && (!hasFixedRule || fixedSplit) && (
        <RoleFeePreview
          gross={grossTotal}
          grossRate={fixedTotal ? undefined : grossRate}
          grossLabel={grossLabel}
          access={access}
          currency={job.currency}
          platformPercent={percent}
          fixedSplit={fixedSplit ?? undefined}
        />
      )}
      <p className="muted commercial-small">
        {t("splitHint")} {t("feeBasis")}
      </p>
      <Button disabled={!online || !valid || save.isPending}>
        {t("savePrice")}
      </Button>
      {save.isError && <Notice kind="error">{t("priceFailed")}</Notice>}
    </form>
  );
}

/** Load the authorized price projection and offer the dialog only for editable offers. */
export function JobPricingPanel({ job }: { job: Job }) {
  const { t, i18n } = useTranslation("platform");
  const { session } = useAuth();
  const actor = session!.user.id;
  const access = useQuery(commissionAccessQuery(actor));
  const fullFinance = Boolean(access.data?.can_manage_gross);
  const scopedPricing = Boolean(access.data?.can_manage_own_course_pricing);
  const canPrice = fullFinance || scopedPricing;
  const billable = !job.company_internal;
  const report = useQuery({
    ...commissionReportJobQuery(actor, job.id),
    enabled: fullFinance && billable,
  });
  const rows = fullFinance ? (report.data ?? []) : [];
  const confirmed = rows.filter(({ claim_id }) => claim_id !== null);
  const offer = rows.find(({ claim_id }) => claim_id === null);
  const needsOfferPolicy =
    !confirmed.length && offer?.pricing_model !== "legacy_net";
  // Accepted snapshots already contain the entire split. For closed jobs,
  // wait for the report before requesting a fallback offer. Keep the reads
  // parallel for editable offers and retain scoped owners' own policy check.
  const editableStatus = job.status === "draft" || job.status === "published";
  const readPolicy =
    canPrice &&
    billable &&
    (!fullFinance ||
      (report.isSuccess
        ? confirmed.length === 0
        : editableStatus && report.isPending));
  const perPosition = (job.capacity ?? 1) > 1 || confirmed.length > 1;
  const policy = useQuery({
    ...offerPolicyQuery(actor, job.id),
    enabled: readPolicy,
    retry: (count, error) =>
      count < 1 && (!("code" in error) || error.code !== "42501"),
  });
  const lifecycle = useQuery({
    ...lifecycleQuery(actor, job.id),
    enabled:
      canPrice && billable && (editableStatus || (fullFinance && perPosition)),
  });
  const [editing, setEditing] = useState(false);
  if (!billable)
    return fullFinance && job.status === "filled" ? (
      <InternalCoursePrice key={job.id} actor={actor} job={job} />
    ) : null;
  if (!access.data || !canPrice) return null;
  if (
    (fullFinance && report.isPending) ||
    (readPolicy && needsOfferPolicy && policy.isPending)
  )
    return <Loading />;
  if (
    !fullFinance &&
    policy.error &&
    "code" in policy.error &&
    policy.error.code === "42501"
  )
    return null;
  if ((fullFinance && report.isError) || (needsOfferPolicy && policy.isError))
    return (
      <ErrorState
        retry={() => {
          if (fullFinance) void report.refetch();
          if (readPolicy) void policy.refetch();
        }}
      />
    );
  const scopePolicy =
    policy.data?.gross_amount != null && policy.data.gross_total_amount != null
      ? {
          gross_amount: policy.data.gross_amount,
          gross_total_amount: policy.data.gross_total_amount,
        }
      : undefined;
  const fixedDailyAmount = policy.data?.platform_share_per_teaching_day;
  const fixedPlatformTotal = policy.data?.platform_total_amount;
  const fixedAmount = policy.data?.platform_share_fixed_total;
  const fixedGross =
    policy.data?.gross_total_amount ?? offer?.gross_total_amount;
  const fixedSplit =
    (fixedDailyAmount != null || fixedAmount != null) &&
    fixedPlatformTotal != null &&
    fixedGross != null
      ? {
          gross: Number(fixedGross),
          platform: fixedPlatformTotal,
          lecturer:
            (Math.round(Number(fixedGross) * 100) -
              Math.round(fixedPlatformTotal * 100)) /
            100,
        }
      : undefined;
  const locked =
    lifecycle.isPending ||
    lifecycle.isError ||
    policy.isError ||
    !lifecycle.data?.can_edit ||
    !editableStatus ||
    confirmed.length > 0;
  const grossLabel = perPosition ? t("grossPositionTotal") : undefined;
  const grossBudget =
    fullFinance && perPosition ? lifecycle.data?.gross_budget : null;
  return (
    <section id="job-pricing" tabIndex={-1}>
      <h2>{t("pricingTitle")}</h2>
      <div className="job-disclosure-content">
        {grossBudget != null && (
          <p>
            {t("offeredGrossBudget")}{" "}
            <strong>{money(grossBudget, job.currency, i18n.language)}</strong>
          </p>
        )}
        {confirmed.length > 0 ? (
          <ConfirmedFees claims={confirmed} perPosition={perPosition} />
        ) : fixedSplit ? (
          <>
            <p className="muted commercial-small">
              {t(
                fixedAmount != null
                  ? "courseShareFixedRecorded"
                  : "courseShareDailyRecorded",
                {
                  amount: money(
                    fixedAmount ?? fixedDailyAmount ?? 0,
                    job.currency,
                    i18n.language,
                  ),
                },
              )}
            </p>
            <RoleFeePreview
              gross={fixedSplit.gross}
              currency={job.currency}
              grossLabel={grossLabel}
              fixedSplit={fixedSplit}
              access={access.data}
            />
          </>
        ) : offer?.pricing_model === "commission" &&
          offer.gross_total_amount !== null &&
          policy.data ? (
          <RoleFeePreview
            gross={Number(offer.gross_total_amount)}
            currency={offer.currency}
            grossRate={Number(offer.gross_amount)}
            grossLabel={grossLabel}
            platformPercent={policy.data.platform_percent_override}
            access={{ ...access.data, ...policy.data }}
          />
        ) : offer ? (
          <>
            <RecordedFee
              record={offer}
              label={t("pricePreview")}
              grossLabel={grossLabel}
            />
            {offer.pricing_model === "legacy_net" && (
              <p className="muted">{t("legacyPricing")}</p>
            )}
          </>
        ) : scopePolicy ? (
          <RoleFeePreview
            gross={scopePolicy.gross_total_amount}
            grossRate={scopePolicy.gross_amount}
            grossLabel={grossLabel}
            currency={job.currency}
            platformPercent={policy.data?.platform_percent_override}
            access={access.data}
          />
        ) : (
          <p className="muted">{t("privateCompensation")}</p>
        )}
        {locked ? (
          <p className="muted commercial-small">{t("acceptedImmutable")}</p>
        ) : (
          <Button variant="secondary" onClick={() => setEditing(true)}>
            {t("configurePrice")}
          </Button>
        )}
        {fullFinance && (
          <Suspense fallback={null}>
            <TrainingCompensationPanel
              actor={actor}
              jobId={job.id}
              zone={job.time_zone}
            />
          </Suspense>
        )}
        <Dialog
          open={editing}
          onOpenChange={setEditing}
          title={t("pricingTitle")}
          description={t("splitHint")}
          wide
        >
          {editing && (
            <EditPrice
              actor={actor}
              job={job}
              record={scopePolicy ?? offer}
              access={access.data}
              platformPercentOverride={policy.data?.platform_percent_override}
              recordedDailyShare={fixedDailyAmount}
              recordedFixedShare={fixedAmount}
              onDone={() => setEditing(false)}
            />
          )}
        </Dialog>
      </div>
    </section>
  );
}

/** Publish a reviewed client request as a real offer through the publication RPC. */
export function PublishClientRequest({
  actor,
  request,
  onDone,
}: {
  actor: string;
  request: ClientRequest;
  onDone: () => void;
}) {
  const { t } = useTranslation("platform");
  const common = useTranslation().t;
  const online = useOnline();
  const client = useQueryClient();
  const access = useQuery(commissionAccessQuery(actor));
  const defaultShare = authoredPlatformShareDefault(access.data);
  const [enteredCommission, setCommission] = useState<string | null>(null);
  const commission = enteredCommission ?? defaultShare?.toString() ?? "";
  const internal = request.gross_total_amount === null;
  const percent = internal
    ? null
    : (parseCourseCommission(commission) ?? defaultShare ?? null);
  const [terms, setTerms] = useState("");
  const publish = useMutation({
    mutationFn: async () => {
      requireOnline();
      if (Number.isNaN(percent)) throw new Error("invalid_price");
      const { data, error } = await db().rpc("publish_client_request", {
        p_request_id: request.id,
        p_platform_percent: percent,
        p_terms: terms.trim(),
        p_requires_contract: !internal,
        p_claim_deadline: null,
      });
      if (error || !data) throw error ?? new Error("unconfirmed");
    },
    onSuccess: async () => {
      await Promise.all([
        client.invalidateQueries({ queryKey: commissionKeys.requests(actor) }),
        client.invalidateQueries({ queryKey: commissionKeys.report(actor) }),
        client.invalidateQueries({ queryKey: commissionKeys.spend(actor) }),
        client.invalidateQueries({ queryKey: ["jobs"] }),
      ]);
      onDone();
    },
  });
  if (access.isPending) return <Loading />;
  if (access.isError) return <ErrorState retry={() => void access.refetch()} />;
  if (!access.data.can_manage_gross) return null;

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        publish.mutate();
      }}
    >
      {!internal && (
        <CourseCommissionField
          id="publish-course-commission"
          value={commission}
          onChange={setCommission}
          disabled={publish.isPending}
          defaultShare={defaultShare}
        />
      )}
      {!internal && (
        <RoleFeePreview
          gross={Number(request.gross_total_amount)}
          grossRate={Number(request.gross_amount)}
          access={access.data}
          currency={request.currency}
          platformPercent={percent}
        />
      )}
      <Field id="publish-client-terms" label={common("terms")}>
        <textarea
          id="publish-client-terms"
          required
          maxLength={10000}
          value={terms}
          onChange={(event) => setTerms(event.target.value)}
          disabled={publish.isPending}
        />
      </Field>
      <p>{common("courseTakeoverRequirements")}</p>
      <div className="form-actions">
        <Button
          disabled={
            !online ||
            publish.isPending ||
            !terms.trim() ||
            Number.isNaN(percent)
          }
        >
          {t("publishRequest")}
        </Button>
      </div>
      {publish.isError && (
        <Notice kind="error">
          {t(
            publish.error.message === "company_offer_content_required"
              ? "requestContentRequired"
              : "priceFailed",
          )}
        </Notice>
      )}
    </form>
  );
}
