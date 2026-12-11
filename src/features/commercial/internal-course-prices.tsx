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
import "./i18n";

const price = z.object({
  amount: z.number().nullable(),
  currency: z.enum(currencyCodes),
});
const customerAmount = z.number().min(0.01).max(1000000).multipleOf(0.01);
type Change = { job_id: string; expected: number | null; amount: number };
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
      const start = run.course_sessions[0]?.starts_at;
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
  const [input, setInput] = useState("");
  const changes = input ? internalCoursePriceChanges(input, rows) : [];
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
    <details>
      <summary>{t("internalCoursePriceImport")}</summary>
      <p className="muted">{t("internalCoursePriceImportHint")}</p>
      <Field
        id="internal-course-price-periods"
        label={t("internalCoursePricePeriods")}
      >
        <textarea
          id="internal-course-price-periods"
          rows={6}
          value={input}
          disabled={save.isPending}
          onChange={(event) => {
            setInput(event.currentTarget.value);
            save.reset();
          }}
        />
      </Field>
      {changes === null && (
        <Notice kind="error">{t("internalCoursePriceInvalid")}</Notice>
      )}
      {changes && changes.length > 0 && (
        <Button
          type="button"
          disabled={!online || save.isPending || changes.length > 120}
          onClick={() => save.mutate(changes)}
        >
          {t("internalCoursePriceApply", { count: changes.length })}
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
    </details>
  );
}

export function InternalCoursePrice({
  actor,
  jobId,
}: {
  actor: string;
  jobId: string;
}) {
  const { t, i18n } = useTranslation("commercial");
  const client = useQueryClient();
  const online = useOnline();
  const [entered, setEntered] = useState<string>();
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
          old && { ...old, amount: saved.amount },
      );
      setEntered(undefined);
      void client.invalidateQueries({ queryKey: ["lecturer-finance", actor] });
      void client.invalidateQueries({ queryKey: ["finance-forecast", actor] });
    },
  });
  if (current.isPending) return <Loading />;
  if (current.isError)
    return <ErrorState retry={() => void current.refetch()} />;
  const amount = customerAmount.safeParse(
    entered === undefined ? NaN : Number(entered),
  );
  const { currency } = current.data;
  const formatted = (value: number | null) =>
    value === null
      ? t("internalCoursePriceMissing")
      : money(value, currency, i18n.language);
  return (
    <section id="job-pricing" className="section-stack">
      <h2>{t("internalCoursePriceTitle")}</h2>
      <p>
        {t("internalCoursePriceBreakdown", {
          price: formatted(current.data.amount),
          platform: formatted(current.data.amount),
          fee: formatted(0),
        })}
      </p>
      <form
        className="form-actions"
        onSubmit={(event) => {
          event.preventDefault();
          if (amount.success)
            save.mutate([
              {
                job_id: jobId,
                expected: current.data.amount,
                amount: amount.data,
              },
            ]);
        }}
      >
        <Field id="internal-course-price" label={t("internalCoursePriceTitle")}>
          <input
            id="internal-course-price"
            type="number"
            step="0.01"
            min="0.01"
            max="1000000"
            value={entered ?? current.data.amount ?? ""}
            disabled={!online || save.isPending}
            onChange={(event) => setEntered(event.target.value)}
          />
        </Field>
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
