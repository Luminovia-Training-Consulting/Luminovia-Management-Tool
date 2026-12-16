/** Staff editors for internal course prices and the associated instructor fee. */
import { useState } from "react";
import { DateTime } from "luxon";
import {
  type QueryClient,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { currencyCodes } from "../../lib/currencies";
import { dateTimeRange, money } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { matchesFinanceReport } from "../analytics/report-cache";
import type { CourseRun } from "../operations/data";
import type { Job } from "../../lib/types";
import { countTeachingDays, scheduledRateQuote } from "./scheduled-rate";
import { adjustedScheduleQuote } from "../admin/schedule-price-adjustments";
import { templateTeachingUnitMinutes } from "../operations/course-building-block-schema";
import "./i18n";

const calculation = z.object({
  mode: z.enum(["per_day", "per_hour", "per_teaching_unit"]),
  rate: z.number(),
  units: z.number().optional(),
  pause: z.number().optional(),
  max_units: z.number().optional(),
  breaks: z
    .array(
      z.object({
        index: z.number().int().nonnegative(),
        start: z.string(),
        end: z.string(),
      }),
    )
    .optional(),
});
const feeMode = z.enum([
  "fixed_total",
  "percentage",
  "per_day",
  "per_hour",
  "per_teaching_unit",
]);
const feeAmount = z.number().min(0).max(1000000).multipleOf(0.01);
const price = z.object({
  calculation: calculation.nullish(),
  amount: z.number().nullable(),
  currency: z.enum(currencyCodes),
  fee: z
    .object({ mode: feeMode, rate: feeAmount, total: feeAmount })
    .nullable()
    .optional(),
});
const customerAmount = z.number().min(0.01).max(1000000).multipleOf(0.01);
type Change = {
  job_id: string;
  expected: number | null;
  amount: number;
  calculation?: z.infer<typeof calculation>;
  fee?: z.infer<typeof price>["fee"];
  expected_fee?: z.infer<typeof price>["fee"];
};
type InternalAssignment = {
  job: NonNullable<CourseRun["jobs"]>[number];
  run: CourseRun;
};
const pricePeriods = z
  .array(
    z.strictObject({
      from: z.iso.date(),
      through: z.iso.date(),
      amount: customerAmount,
    }),
  )
  .min(1)
  .max(20)
  .refine((periods) => {
    const sorted = [...periods].sort((a, b) => a.from.localeCompare(b.from));
    return sorted.every(
      (period, index) =>
        period.from <= period.through &&
        (index === 0 || sorted[index - 1].through < period.from),
    );
  });

function internalCoursePriceChanges(
  input: string,
  rows: readonly InternalAssignment[],
) {
  try {
    const periods = pricePeriods.parse(JSON.parse(input));
    return rows.flatMap(({ job, run }): Change[] => {
      const start = run.course_sessions.reduce<string | undefined>(
        (earliest, slot) =>
          !earliest || Date.parse(slot.starts_at) < Date.parse(earliest)
            ? slot.starts_at
            : earliest,
        undefined,
      );
      if (!start) return [];
      const date = DateTime.fromISO(start).setZone(run.time_zone).toISODate();
      const period =
        date &&
        periods.find(({ from, through }) => from <= date && date <= through);
      return period
        ? [{ job_id: job.id, expected: null, amount: period.amount }]
        : [];
    });
  } catch {
    return null;
  }
}

async function saveInternalPrices(changes: Change[]) {
  requireOnline();
  const { data, error } = await db().rpc("save_internal_course_prices", {
    p_prices: changes,
  });
  if (error) throw error;
  return z.number().int().nonnegative().parse(data);
}

/** Refresh financial projections after a confirmed write. A single price editor
 * already patches its own detail. A period import can update several jobs. */
function refreshInternalRevenue(
  client: QueryClient,
  actor: string,
  imported?: readonly Change[],
  editedJob?: string,
) {
  const changedJobs = new Set(imported?.map(({ job_id }) => job_id));
  return client.invalidateQueries({
    predicate: ({ queryKey }) =>
      queryKey[1] === actor &&
      (queryKey[0] === "finance-forecast" ||
        queryKey[0] === "finance" ||
        (queryKey[0] === "claims" &&
          queryKey[2] === "job" &&
          typeof queryKey[3] === "string" &&
          (editedJob === queryKey[3] || changedJobs.has(queryKey[3]))) ||
        matchesFinanceReport(queryKey) ||
        (queryKey[0] === "internal-course-price" &&
          typeof queryKey[2] === "string" &&
          changedJobs.has(queryKey[2]))),
  });
}

export function InternalCoursePriceImport({
  actor,
  rows,
}: {
  actor: string;
  rows: readonly InternalAssignment[];
}) {
  const { t } = useTranslation("commercial");
  const online = useOnline();
  const client = useQueryClient();
  const [jsonMode, setJsonMode] = useState(false);
  const [input, setInput] = useState("");
  const [periods, setPeriods] = useState([
    { from: "", through: "", amount: "" },
  ]);
  const serializePeriods = () => {
    const parsed = pricePeriods.safeParse(
      periods.map(({ from, through, amount }) => ({
        from,
        through,
        amount: Number(amount),
      })),
    );
    return parsed.success ? JSON.stringify(parsed.data) : "";
  };
  const serialized = jsonMode ? input.trim() : serializePeriods();
  const changes = serialized
    ? internalCoursePriceChanges(serialized, rows)
    : jsonMode ||
        periods.every(
          ({ from, through, amount }) => !from && !through && !amount,
        )
      ? []
      : null;
  const save = useMutation({
    mutationFn: saveInternalPrices,
    onSuccess: (_, submitted) => {
      void refreshInternalRevenue(client, actor, submitted);
    },
  });
  return (
    <section className="internal-course-price-import">
      <h3>{t("internalCoursePriceImport")}</h3>
      <p className="muted">{t("internalCoursePriceImportHint")}</p>
      <Button
        type="button"
        variant="secondary"
        disabled={save.isPending}
        onClick={() => {
          setJsonMode(!jsonMode);
          save.reset();
        }}
      >
        {t(
          jsonMode
            ? "internalCoursePriceForm"
            : "internalCoursePriceJsonOptional",
        )}
      </Button>
      {!jsonMode ? (
        <>
          <div className="internal-course-price-periods">
            {periods.map((period, index) => (
              <fieldset key={index}>
                <legend>
                  {t("internalCoursePricePeriodNumber", { number: index + 1 })}
                </legend>
                <Field
                  id={`internal-course-price-from-${index}`}
                  label={t("internalCoursePriceFrom")}
                >
                  <input
                    id={`internal-course-price-from-${index}`}
                    type="date"
                    value={period.from}
                    disabled={save.isPending}
                    onChange={(event) => {
                      setPeriods((current) =>
                        current.map((row, i) =>
                          i === index
                            ? { ...row, from: event.target.value }
                            : row,
                        ),
                      );
                      save.reset();
                    }}
                  />
                </Field>
                <Field
                  id={`internal-course-price-through-${index}`}
                  label={t("internalCoursePriceThrough")}
                >
                  <input
                    id={`internal-course-price-through-${index}`}
                    type="date"
                    value={period.through}
                    disabled={save.isPending}
                    onChange={(event) => {
                      setPeriods((current) =>
                        current.map((row, i) =>
                          i === index
                            ? { ...row, through: event.target.value }
                            : row,
                        ),
                      );
                      save.reset();
                    }}
                  />
                </Field>
                <Field
                  id={`internal-course-price-amount-${index}`}
                  label={t("internalCoursePriceAmount")}
                >
                  <input
                    id={`internal-course-price-amount-${index}`}
                    type="number"
                    min="0.01"
                    max="1000000"
                    step="0.01"
                    value={period.amount}
                    disabled={save.isPending}
                    onChange={(event) => {
                      setPeriods((current) =>
                        current.map((row, i) =>
                          i === index
                            ? { ...row, amount: event.target.value }
                            : row,
                        ),
                      );
                      save.reset();
                    }}
                  />
                </Field>
                {periods.length > 1 && (
                  <Button
                    type="button"
                    variant="secondary"
                    disabled={save.isPending}
                    onClick={() => {
                      save.reset();
                      setPeriods((current) =>
                        current.filter((_, i) => i !== index),
                      );
                    }}
                  >
                    {t("internalCoursePriceRemovePeriod")}
                  </Button>
                )}
              </fieldset>
            ))}
          </div>
          <Button
            type="button"
            variant="secondary"
            disabled={save.isPending || periods.length >= 20}
            onClick={() => {
              setPeriods((current) => [
                ...current,
                { from: "", through: "", amount: "" },
              ]);
              save.reset();
            }}
          >
            {t("internalCoursePriceAddPeriod")}
          </Button>
        </>
      ) : (
        <Field
          id="internal-course-price-periods-json"
          label={t("internalCoursePricePeriods")}
        >
          <textarea
            id="internal-course-price-periods-json"
            rows={5}
            value={input}
            disabled={save.isPending}
            onChange={(event) => {
              setInput(event.currentTarget.value);
              save.reset();
            }}
          />
        </Field>
      )}
      {serialized && changes?.length === 0 && (
        <Notice>{t("internalCoursePriceNoMatch")}</Notice>
      )}
      {changes === null && (
        <Notice kind="error">{t("internalCoursePriceInvalid")}</Notice>
      )}
      {changes && changes.length > 0 && (
        <Button
          type="button"
          disabled={!online || save.isPending || changes.length > 120}
          onClick={() => save.mutate(changes)}
        >
          {t(
            changes.length === 1
              ? "internalCoursePriceApplySingle"
              : "internalCoursePriceApply",
            { count: changes.length },
          )}
        </Button>
      )}
      {save.isError && (
        <Notice kind="error">{t("internalCoursePriceImportError")}</Notice>
      )}
      {save.isSuccess && (
        <Notice kind="success">
          {t("internalCoursePricesSaved", { count: save.data })}
        </Notice>
      )}
    </section>
  );
}

export function InternalCoursePrice({
  actor,
  job,
}: {
  actor: string;
  job: Job;
}) {
  const jobId = job.id;
  const { t, i18n } = useTranslation("commercial");
  const client = useQueryClient();
  const online = useOnline();
  const [entered, setEntered] = useState<string>();
  const [feeBasis, setFeeBasis] = useState<z.infer<typeof feeMode>>();
  const [feeEntered, setFeeEntered] = useState<string>();
  const [pauseInput, setPauseInput] = useState<string>();
  const [unitInput, setUnitInput] = useState<string>();
  const [maxInput, setMaxInput] = useState<string>();
  const [targetSession, setTargetSession] = useState(0);
  const [breakInput, setBreakInput] =
    useState<{ index: number; start: string; end: string }[]>();
  const [chosenBasis, setBasis] = useState<
    "fixed_total" | "per_day" | "per_hour" | "per_teaching_unit"
  >();
  const key = ["internal-course-price", actor, jobId];
  const current = useQuery({
    queryKey: key,
    queryFn: async () => {
      const { data, error } = await db().rpc("internal_course_price", {
        p_job_id: jobId,
      });
      if (error) throw error;
      return price.parse(data);
    },
  });
  const save = useMutation({
    mutationFn: saveInternalPrices,
    onSuccess: (_, [saved]) => {
      client.setQueryData(
        key,
        (old: z.infer<typeof price> | undefined) =>
          old && {
            ...old,
            amount: saved.amount,
            calculation: saved.calculation,
            fee: saved.fee,
          },
      );
      setEntered(undefined);
      setFeeEntered(undefined);
      setFeeBasis(undefined);
      setBasis(undefined);
      setPauseInput(undefined);
      setUnitInput(undefined);
      setMaxInput(undefined);
      setBreakInput(undefined);
      void refreshInternalRevenue(client, actor, undefined, job.id);
    },
  });
  if (current.isPending) return <Loading />;
  if (current.isError)
    return <ErrorState retry={() => void current.refetch()} />;
  const saved = current.data.calculation;
  const basis = chosenBasis ?? saved?.mode ?? "fixed_total";
  const pauseText = pauseInput ?? String(saved?.pause ?? "");
  const unitText = unitInput ?? String(saved?.units ?? "");
  const pause = Number(pauseText);
  const units = Number(unitText);
  const rateText = entered ?? String(saved?.rate ?? current.data.amount ?? "");
  const rate = rateText.trim() ? Number(rateText) : NaN;
  const sessions = [...(job.job_sessions ?? [])].sort(
    (a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at),
  );
  const maxText = maxInput ?? String(saved?.max_units ?? "");
  const max = Number(maxText);
  const breaks = breakInput ?? saved?.breaks ?? [];
  const selectedSession = sessions[targetSession] ? targetSession : 0;
  const sessionTitle = (index: number) =>
    t("internalBreakSession", {
      number: index + 1,
      date: dateTimeRange(
        sessions[index].starts_at,
        sessions[index].ends_at,
        i18n.language,
        job.time_zone,
      ),
    });
  const validMax =
    !maxText ||
    (max > 0 &&
      max <= 32 &&
      z.number().multipleOf(0.01).safeParse(max).success);
  const byUnit = basis === "per_teaching_unit";
  const timeBased = basis === "per_hour" || byUnit;
  const validPause =
    Number.isInteger(pause) &&
    pause >= 0 &&
    pause <= 1439 &&
    sessions.every(
      (slot) =>
        Date.parse(slot.ends_at) - Date.parse(slot.starts_at) > pause * 60000,
    );
  const days =
    byUnit && unitText ? countTeachingDays(sessions, job.time_zone) : null;
  const validRate = customerAmount.safeParse(rate).success;
  const quote =
    basis === "fixed_total" ||
    !validRate ||
    (timeBased &&
      (!validPause ||
        (byUnit && !validMax) ||
        breaks.some(({ index }) => index >= sessions.length) ||
        (breaks.length > 0 && (!!pause || !!unitText)) ||
        (!!unitText && !!pause)))
      ? null
      : byUnit && unitText
        ? days &&
          units > 0 &&
          units <= 32 &&
          z.number().multipleOf(0.01).safeParse(units).success
          ? {
              quantity: Math.min(units, maxText ? max : units) * days,
              total:
                Math.round(
                  (Math.round(rate * 100) *
                    Math.round(Math.min(units, maxText ? max : units) * 100) *
                    days) /
                    100,
                ) / 100,
            }
          : null
        : basis === "per_day"
          ? scheduledRateQuote(
              rate,
              basis,
              sessions,
              job.time_zone,
              templateTeachingUnitMinutes,
            )
          : adjustedScheduleQuote(
              rate,
              basis,
              sessions,
              job.time_zone,
              templateTeachingUnitMinutes,
              sessions.map((_, index) => ({
                units: "",
                breakMinutes: breaks.length ? "" : pauseText || "",
                breaks: breaks
                  .filter((entry) => entry.index === index)
                  .map(({ start, end }) => ({ start, end })),
              })),
              byUnit ? maxText : "",
            );
  const amount = customerAmount.safeParse(
    basis === "fixed_total" ? rate : quote?.total,
  );
  const savedFee = current.data.fee;
  const activeFeeMode = feeBasis ?? savedFee?.mode ?? "fixed_total";
  const feeRateText = feeEntered ?? String(savedFee?.rate ?? 0);
  const feeRate = feeRateText.trim() ? Number(feeRateText) : NaN;
  const percentage = activeFeeMode === "percentage";
  const validFeeRate =
    feeAmount.safeParse(feeRate).success && (!percentage || feeRate <= 100);
  const feeByUnit = activeFeeMode === "per_teaching_unit";
  const feeTimeBased = activeFeeMode === "per_hour" || feeByUnit;
  const feeScheduleQuote = !validFeeRate
    ? null
    : activeFeeMode === "per_day"
      ? scheduledRateQuote(
          feeRate,
          "per_day",
          sessions,
          job.time_zone,
          templateTeachingUnitMinutes,
        )
      : feeTimeBased
        ? feeByUnit && byUnit && unitText
          ? days && units > 0 && units <= 32 && validMax
            ? {
                total:
                  Math.round(
                    (Math.round(feeRate * 100) *
                      Math.round(Math.min(units, maxText ? max : units) * 100) *
                      days) /
                      100,
                  ) / 100,
              }
            : null
          : adjustedScheduleQuote(
              feeRate,
              activeFeeMode,
              sessions,
              job.time_zone,
              templateTeachingUnitMinutes,
              sessions.map((_, index) => ({
                units: "",
                breakMinutes:
                  !timeBased || breaks.length ? "" : pauseText || "",
                breaks: (timeBased ? breaks : [])
                  .filter((entry) => entry.index === index)
                  .map(({ start, end }) => ({ start, end })),
              })),
              feeByUnit && byUnit ? maxText : "",
            )
        : null;
  const feeTotal = !validFeeRate
    ? null
    : feeRate === 0
      ? 0
      : percentage
        ? amount.success
          ? Math.floor(
              (Math.round(amount.data * 100) * Math.round(feeRate * 100) +
                5000) /
                10000,
            ) / 100
          : null
        : activeFeeMode === "fixed_total"
          ? feeRate
          : (feeScheduleQuote?.total ?? null);
  const validFee =
    feeTotal !== null &&
    Number.isFinite(feeTotal) &&
    feeTotal >= 0 &&
    (!amount.success || feeTotal <= amount.data);
  const { currency } = current.data;
  const formatted = (value: number | null) =>
    value === null
      ? t("internalCoursePriceMissing")
      : money(value, currency, i18n.language);
  const priceError =
    !validRate && (entered !== undefined || rateText !== "")
      ? t("internalPriceInvalidRate")
      : quote && !amount.success
        ? t("internalPriceInvalidTotal")
        : undefined;
  const feeError = !validFeeRate
    ? t(percentage ? "internalFeeInvalidPercent" : "internalFeeInvalidRate")
    : !amount.success || validFee
      ? undefined
      : feeTotal !== null && feeTotal > amount.data
        ? t("internalFeeOverBudget", {
            fee: formatted(feeTotal),
            price: formatted(amount.data),
          })
        : t("internalFeeInvalidSchedule");
  return (
    <section
      id="job-pricing"
      className="section-stack internal-price-panel"
      tabIndex={-1}
    >
      <h2>{t("internalCoursePriceTitle")}</h2>
      <div className="platform-split">
        <div>
          <span>{t("internalSavedPrice")}</span>
          <strong>{formatted(current.data.amount)}</strong>
        </div>
        <div>
          <span>{t("internalPlatform")}</span>
          <strong>
            {formatted(
              current.data.amount === null
                ? null
                : current.data.amount - (savedFee?.total ?? 0),
            )}
          </strong>
        </div>
        <div>
          <span>{t("internalPersonal")}</span>
          <strong>{formatted(savedFee?.total ?? 0)}</strong>
        </div>
      </div>
      <form
        className="internal-price-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (
            online &&
            !save.isPending &&
            amount.success &&
            validFee &&
            feeTotal !== null
          )
            save.mutate([
              {
                job_id: jobId,
                expected: current.data.amount,
                amount: amount.data,
                fee: { mode: activeFeeMode, rate: feeRate, total: feeTotal },
                expected_fee: savedFee ?? null,
                ...(basis !== "fixed_total"
                  ? {
                      calculation: {
                        mode: basis,
                        rate,
                        ...(timeBased && pause ? { pause } : {}),
                        ...(byUnit && units ? { units } : {}),
                        ...(byUnit && maxText ? { max_units: max } : {}),
                        ...(timeBased && breaks.length ? { breaks } : {}),
                      },
                    }
                  : {}),
              },
            ]);
        }}
      >
        <div className="form-row">
          <Field id="internal-price-basis" label={t("internalPriceBasis")}>
            <select
              id="internal-price-basis"
              value={basis}
              disabled={!online || save.isPending}
              onChange={(event) => {
                setBasis(event.target.value as typeof basis);
                setEntered("");
                setUnitInput("");
                setPauseInput("");
                setMaxInput("");
                setBreakInput([]);
                save.reset();
              }}
            >
              <option value="fixed_total">{t("internalPriceFixed")}</option>
              <option value="per_day">{t("internalPriceDay")}</option>
              <option value="per_hour">{t("internalPriceHour")}</option>
              <option value="per_teaching_unit">
                {t("internalPriceUnit")}
              </option>
            </select>
          </Field>
          <Field
            id="internal-course-price"
            error={priceError}
            label={t(
              basis === "fixed_total"
                ? "internalPriceTotal"
                : "internalPriceRate",
            )}
            hint={currency}
          >
            <input
              id="internal-course-price"
              required
              type="number"
              step="0.01"
              min="0.01"
              max="1000000"
              value={rateText}
              disabled={!online || save.isPending}
              onChange={(event) => {
                setEntered(event.target.value);
                save.reset();
              }}
            />
          </Field>
        </div>
        {byUnit && (
          <div className="form-row">
            <Field
              id="internal-units"
              label={t("internalUnits")}
              hint={t("internalPriceUnitHint")}
            >
              <input
                type="number"
                id="internal-units"
                step="0.01"
                min="0.01"
                max="32"
                value={unitText}
                disabled={
                  !online ||
                  save.isPending ||
                  (!unitText && (!!pause || breaks.length > 0))
                }
                onChange={(event) => {
                  setUnitInput(event.target.value);
                  save.reset();
                }}
              />
            </Field>
            <Field id="internal-max-units" label={t("internalMaxUnits")}>
              <input
                id="internal-max-units"
                type="number"
                step="0.01"
                min="0.01"
                max="32"
                value={maxText}
                disabled={!online || save.isPending}
                onChange={(event) => {
                  setMaxInput(event.target.value);
                  save.reset();
                }}
              />
            </Field>
          </div>
        )}
        {timeBased && (
          <>
            <p className="muted">{t("internalBreakHint")}</p>
            <Field id="internal-pause" label={t("internalPause")}>
              <input
                type="number"
                id="internal-pause"
                step="1"
                min="0"
                max="1439"
                value={pauseText}
                disabled={
                  !online ||
                  save.isPending ||
                  (!pauseText && (!!unitText || breaks.length > 0))
                }
                onChange={(event) => {
                  setPauseInput(event.target.value);
                  save.reset();
                }}
              />
            </Field>
            {sessions.length > 0 && (
              <div className="internal-break-picker">
                <Field
                  id="internal-break-target"
                  label={t("internalBreakTarget", { zone: job.time_zone })}
                >
                  <select
                    id="internal-break-target"
                    disabled={!online || save.isPending}
                    value={selectedSession}
                    onChange={(event) =>
                      setTargetSession(Number(event.target.value))
                    }
                  >
                    {sessions.map((slot, index) => (
                      <option key={slot.starts_at} value={index}>
                        {sessionTitle(index)}
                      </option>
                    ))}
                  </select>
                </Field>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={
                    !online ||
                    save.isPending ||
                    !!pause ||
                    !!unitText ||
                    breaks.filter((entry) => entry.index === selectedSession)
                      .length >= 12
                  }
                  onClick={() => {
                    setBreakInput([
                      ...breaks,
                      { index: selectedSession, start: "", end: "" },
                    ]);
                    save.reset();
                  }}
                >
                  {t("internalBreakAdd")}
                </Button>
              </div>
            )}
            {sessions.map(
              (slot, index) =>
                breaks.some((entry) => entry.index === index) && (
                  <fieldset
                    key={slot.starts_at}
                    className="internal-price-breaks"
                  >
                    <legend>{sessionTitle(index)}</legend>
                    {breaks.map(
                      (entry, row) =>
                        entry.index === index && (
                          <div className="form-row" key={row}>
                            <Field
                              id={`internal-break-start-${row}`}
                              label={t("internalBreakStart")}
                            >
                              <input
                                id={`internal-break-start-${row}`}
                                type="time"
                                value={entry.start}
                                disabled={!online || save.isPending}
                                onChange={(event) => {
                                  setBreakInput(
                                    breaks.map((item, i) =>
                                      i === row
                                        ? { ...item, start: event.target.value }
                                        : item,
                                    ),
                                  );
                                  save.reset();
                                }}
                              />
                            </Field>
                            <Field
                              id={`internal-break-end-${row}`}
                              label={t("internalBreakEnd")}
                            >
                              <input
                                id={`internal-break-end-${row}`}
                                type="time"
                                value={entry.end}
                                disabled={!online || save.isPending}
                                onChange={(event) => {
                                  setBreakInput(
                                    breaks.map((item, i) =>
                                      i === row
                                        ? { ...item, end: event.target.value }
                                        : item,
                                    ),
                                  );
                                  save.reset();
                                }}
                              />
                            </Field>
                            <Button
                              type="button"
                              variant="secondary"
                              disabled={save.isPending}
                              onClick={() => {
                                setBreakInput(
                                  breaks.filter((_, i) => i !== row),
                                );
                                save.reset();
                              }}
                            >
                              {t("internalBreakRemove")}
                            </Button>
                          </div>
                        ),
                    )}
                  </fieldset>
                ),
            )}
          </>
        )}
        {basis !== "fixed_total" && !priceError && rateText && (
          <p
            className={quote ? "internal-price-preview" : "muted"}
            aria-live="polite"
          >
            {quote
              ? t("internalPriceCalculated", {
                  unit: t(
                    byUnit
                      ? "internalQuantityUnit"
                      : basis === "per_hour"
                        ? "internalQuantityHour"
                        : "internalQuantityDay",
                    { count: quote.quantity },
                  ),
                  quantity: quote.quantity.toLocaleString(i18n.language, {
                    maximumFractionDigits: 2,
                  }),
                  amount: formatted(quote.total),
                })
              : t("internalPriceMissingSchedule")}
          </p>
        )}
        <fieldset className="internal-fee-editor">
          <legend>{t("internalFeeTitle")}</legend>
          <div className="form-row">
            <Field id="internal-fee-mode" label={t("internalFeeBasis")}>
              <select
                id="internal-fee-mode"
                value={activeFeeMode}
                disabled={!online || save.isPending}
                onChange={(event) => {
                  setFeeBasis(feeMode.parse(event.target.value));
                  setFeeEntered("");
                  save.reset();
                }}
              >
                <option value="fixed_total">{t("internalFeeFixed")}</option>
                <option value="percentage">{t("internalFeePercentage")}</option>
                <option value="per_day">{t("internalPriceDay")}</option>
                <option value="per_hour">{t("internalPriceHour")}</option>
                <option value="per_teaching_unit">
                  {t("internalPriceUnit")}
                </option>
              </select>
            </Field>
            <Field
              id="internal-fee-rate"
              error={feeError}
              label={t("internalFeeRate")}
              hint={activeFeeMode === "percentage" ? "%" : currency}
            >
              <input
                id="internal-fee-rate"
                required
                type="number"
                step="0.01"
                min="0"
                max={activeFeeMode === "percentage" ? 100 : 1000000}
                value={feeRateText}
                disabled={!online || save.isPending}
                onChange={(event) => {
                  setFeeEntered(event.target.value);
                  save.reset();
                }}
              />
            </Field>
          </div>
          {amount.success && validFee && feeTotal !== null && (
            <p className="internal-price-preview" aria-live="polite">
              {t("internalFeePreview", {
                personal: formatted(feeTotal),
                platform: formatted(
                  (Math.round(amount.data * 100) - Math.round(feeTotal * 100)) /
                    100,
                ),
              })}
            </p>
          )}
        </fieldset>
        <Button
          type="submit"
          disabled={!online || !amount.success || !validFee || save.isPending}
        >
          {t("internalCoursePriceSave")}
        </Button>
      </form>
      {save.isError && <ErrorState retry={() => void current.refetch()} />}
      {save.isSuccess && (
        <Notice kind="success">{t("internalCoursePriceSaved")}</Notice>
      )}
    </section>
  );
}
