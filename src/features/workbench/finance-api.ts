/** Scoped finance forecast and operations queries, with bounded period validation. */
import { queryOptions } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { z } from "zod";
import { browserForecast, paymentProjection } from "./forecast-inputs";
import { db } from "../../lib/supabase";
import { controlSchema, forecastSchema } from "./finance-schema";
export type { ControlCenter } from "./finance-schema";

const periodSchema = (maxDays: number) =>
  z.object({ from: z.string(), until: z.string() }).refine((value) => {
    const from = DateTime.fromISO(value.from, { zone: "UTC" }),
      until = DateTime.fromISO(value.until, { zone: "UTC" });
    return (
      /^\d{4}-\d{2}-\d{2}$/.test(value.from) &&
      /^\d{4}-\d{2}-\d{2}$/.test(value.until) &&
      from.isValid &&
      until.isValid &&
      until > from &&
      until.diff(from, "days").days <= maxDays
    );
  });
export const financePeriodSchema = periodSchema(93);
export const forecastPeriodSchema = periodSchema(367);
export type FinancePeriod = z.infer<typeof financePeriodSchema>;
export const forecastQuery = (
  actor: string,
  period: FinancePeriod,
  probability: number,
  enabled: boolean,
  projection?: "confirmed" | "payments",
) =>
  queryOptions({
    queryKey: [
      "finance-forecast",
      actor,
      period,
      probability,
      ...(projection ? [projection] : []),
    ],
    enabled,
    queryFn: async ({ signal }) => {
      forecastPeriodSchema.parse(period);
      const request = {
        p_from: period.from,
        p_until: period.until,
        p_pipeline_probability: probability,
      };
      // Both the installed Supabase contract and SQLx accept these projections.
      // Payment dates are independent of the assignment window.
      const call = projection
        ? db().rpc("finance_forecast", {
            ...request,
            p_projection: projection === "payments" ? "full" : "confirmed",
            p_pipeline_probability: 0,
          })
        : db().rpc("finance_forecast", request);
      const { data, error } = await call.abortSignal(signal);
      if (error) throw error;
      if (!projection) return forecastSchema.parse(data);
      const report = browserForecast(data);
      if (projection !== "payments") return report;
      return paymentProjection(report);
    },
    staleTime: 15000,
    retry: false,
  });
export const controlCenterQuery = (
  actor: string,
  period: FinancePeriod,
  enabled: boolean,
) =>
  queryOptions({
    queryKey: ["control-center", actor, period],
    enabled,
    queryFn: async ({ signal }) => {
      financePeriodSchema.parse(period);
      const { data, error } = await db()
        .rpc("control_center", { p_from: period.from, p_until: period.until })
        .abortSignal(signal);
      if (error) throw error;
      return controlSchema.parse(data);
    },
    staleTime: 15000,
    retry: false,
  });
