import { queryOptions } from "@tanstack/react-query";
import { db } from "../../lib/supabase";
import {
  analyticsAccessSchema,
  analyticsReportSchema,
  type AnalyticsScope,
} from "./schema";

import { analyticsUntil, type AnalyticsPeriod } from "./period";

export const analyticsAccessQuery = (actor: string) =>
  queryOptions({
    queryKey: ["analytics", actor, "access"],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("analytics_access")
        .abortSignal(signal);
      if (error) throw error;
      return analyticsAccessSchema.parse(data);
    },
    retry: false,
    refetchInterval: 30000,
  });

/** A file export supplies its verified token and calls this read outside the query cache. */
export async function readAnalyticsReport(
  scope: AnalyticsScope,
  organisation: string | null,
  period: AnalyticsPeriod,
  { signal, accessToken }: { signal?: AbortSignal; accessToken?: string },
) {
  const until = analyticsUntil(period);
  if (!until || (scope === "company" && !organisation))
    throw new Error("invalid_finance_report_selection");
  const request = db().rpc("analytics_report", {
    p_scope: scope,
    p_from: period.from,
    p_until: until,
    p_organisation_id: organisation,
  });
  const authorized =
    accessToken === undefined
      ? request
      : request.setHeader("Authorization", `Bearer ${accessToken}`);
  const { data, error } = await (signal
    ? authorized.abortSignal(signal)
    : authorized);
  if (error) throw error;
  return analyticsReportSchema.parse(data);
}

export const analyticsReportQuery = (
  actor: string,
  scope: AnalyticsScope,
  organisation: string | null,
  period: AnalyticsPeriod,
) => {
  const until = analyticsUntil(period);
  return queryOptions({
    queryKey: ["analytics", actor, scope, organisation, period],
    enabled: Boolean(until && (scope !== "company" || organisation)),
    queryFn: ({ signal }) =>
      readAnalyticsReport(scope, organisation, period, { signal }),
    retry: false,
    refetchInterval: 30000,
  });
};
