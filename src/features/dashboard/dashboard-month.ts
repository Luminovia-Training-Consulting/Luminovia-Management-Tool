import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { useDeadlineClock } from "../../lib/deadline-clock";
import { analyticsReportQuery } from "../analytics/api";

/** Use one personal monthly report for the dashboard's schedule and financial figures. */
export function useDashboardMonth(
  actor: string,
  zone: string,
  enabled: boolean,
) {
  const [observed, setObserved] = useState(Date.now);
  const month = DateTime.fromMillis(observed, { zone }).startOf("month");
  const nextMonth = month.plus({ months: 1 });
  useDeadlineClock(enabled ? nextMonth.toMillis() : Infinity, setObserved);
  const from = month.toISODate() ?? "";
  const report = useQuery({
    ...analyticsReportQuery(actor, "personal", null, {
      from,
      through: nextMonth.minus({ days: 1 }).toISODate() ?? "",
    }),
    enabled,
    refetchInterval: false,
  });
  const result = report.isSuccess
    ? report.data.months.find((row) => row.month === from)
    : undefined;
  return { report, result, month };
}

export type DashboardMonth = ReturnType<typeof useDashboardMonth>;
