import { useState } from "react";
import { DateTime } from "luxon";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { currencyCodes } from "../../lib/currencies";
import { money } from "../../lib/dates";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import type { CourseRun } from "../operations/data";
import type { Job } from "../../lib/types";
import { countTeachingDays, scheduledRateQuote } from "./scheduled-rate";
import { templateTeachingUnitMinutes } from "../operations/course-building-block-schema";
import "./i18n";

const calculation = z.object({
  mode: z.enum(["per_day", "per_teaching_unit"]),
  rate: z.number(),
  units: z.number().optional(),
  pause: z.number().optional(),
});
const price = z.object({
  calculation: calculation.nullish(),
  amount: z.number().nullable(),
  currency: z.enum(currencyCodes),
});
const customerAmount = z.number().min(0.01).max(1000000).multipleOf(0.01);
type Change = {
  job_id: string;
  expected: number | null;
  amount: number;
  calculation?: z.infer<typeof calculation>;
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
    onSuccess: () => {
      void client.invalidateQueries({
        queryKey: ["internal-course-price", actor],
      });
      void client.invalidateQueries({ queryKey: ["lecturer-finance", actor] });
      void client.invalidateQueries({ queryKey: ["finance-forecast", actor] });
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
  const [pauseInput, setPauseInput] = useState<string>();
  const [unitInput, setUnitInput] = useState<string>();
  const [chosenBasis, setBasis] = useState<
    "fixed_total" | "per_day" | "per_teaching_unit"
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
          },
      );
      setEntered(undefined);
      setBasis(undefined);
      setPauseInput(undefined);
      setUnitInput(undefined);
      void client.invalidateQueries({ queryKey: ["lecturer-finance", actor] });
      void client.invalidateQueries({ queryKey: ["finance-forecast", actor] });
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
  const sessions = job.job_sessions ?? [];
  const byUnit = basis === "per_teaching_unit";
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
  const quote =
    basis === "fixed_total" ||
    !customerAmount.safeParse(rate).success ||
    (byUnit && !validPause)
      ? null
      : byUnit && unitText
        ? days &&
          units > 0 &&
          units <= 32 &&
          z.number().multipleOf(0.01).safeParse(units).success
          ? {
              quantity: units * days,
              total:
                Math.round(
                  (Math.round(rate * 100) * Math.round(units * 100) * days) /
                    100,
                ) / 100,
            }
          : null
        : scheduledRateQuote(
            rate,
            basis,
            sessions,
            job.time_zone,
            templateTeachingUnitMinutes,
            byUnit && pause
              ? sessions.map((slot) => ({ ...slot, minutes: pause }))
              : undefined,
          );
  const amount = customerAmount.safeParse(
    basis === "fixed_total" ? rate : quote?.total,
  );
  const { currency } = current.data;
  const formatted = (value: number | null) =>
    value === null
      ? t("internalCoursePriceMissing")
      : money(value, currency, i18n.language);
  return (
    <section
      id="job-pricing"
      className="section-stack internal-price-panel"
      tabIndex={-1}
    >
      <h2>{t("internalCoursePriceTitle")}</h2>
      <div className="platform-split">
        <div>
          <span>{t("internalPriceTotal")}</span>
          <strong>{formatted(current.data.amount)}</strong>
        </div>
        <div>
          <span>{t("internalPlatform")}</span>
          <strong>{formatted(current.data.amount)}</strong>
        </div>
        <div>
          <span>{t("internalPersonal")}</span>
          <strong>{formatted(0)}</strong>
        </div>
      </div>
      <form
        className="internal-price-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (amount.success)
            save.mutate([
              {
                job_id: jobId,
                expected: current.data.amount,
                amount: amount.data,
                ...(basis !== "fixed_total"
                  ? {
                      calculation: {
                        mode: basis,
                        rate,
                        ...(byUnit && pause ? { pause } : {}),
                        ...(byUnit && units ? { units } : {}),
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
                save.reset();
              }}
            >
              <option value="fixed_total">{t("internalPriceFixed")}</option>
              <option value="per_day">{t("internalPriceDay")}</option>
              <option value="per_teaching_unit">
                {t("internalPriceUnit")}
              </option>
            </select>
          </Field>
          <Field
            id="internal-course-price"
            label={t(
              basis === "fixed_total"
                ? "internalPriceTotal"
                : "internalPriceRate",
            )}
            hint={currency}
          >
            <input
              id="internal-course-price"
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
                disabled={!online || save.isPending}
                onChange={(event) => {
                  setUnitInput(event.target.value);
                  save.reset();
                }}
              />
            </Field>
            <Field id="internal-pause" label={t("internalPause")}>
              <input
                type="number"
                id="internal-pause"
                step="1"
                min="0"
                max="1439"
                value={pauseText}
                disabled={!online || save.isPending}
                onChange={(event) => {
                  setPauseInput(event.target.value);
                  save.reset();
                }}
              />
            </Field>
          </div>
        )}
        {basis !== "fixed_total" && rateText && (
          <p className="muted" aria-live="polite">
            {quote
              ? t("internalPriceCalculated", {
                  quantity: quote.quantity.toLocaleString(i18n.language, {
                    maximumFractionDigits: 2,
                  }),
                  amount: formatted(quote.total),
                })
              : t("internalPriceMissingSchedule")}
          </p>
        )}
        <Button
          type="submit"
          disabled={!online || !amount.success || save.isPending}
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
