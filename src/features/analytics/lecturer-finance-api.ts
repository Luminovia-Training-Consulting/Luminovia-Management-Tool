/** Actor-bound reads of individual lecturer finance. File exports repeat the native report read. */
import { queryOptions } from "@tanstack/react-query";
import { db } from "../../lib/supabase";
import { analyticsUntil, type AnalyticsPeriod } from "./period";
import {
  staffLecturerFinanceAccountsSchema,
  staffLecturerFinanceReportSchema,
} from "./lecturer-finance-schema";

export const staffLecturerFinanceAccountsQuery = (
  actor: string,
  search: string,
) =>
  queryOptions({
    queryKey: ["lecturer-finance", actor, "accounts", search],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("staff_lecturer_finance_accounts", { p_search: search })
        .abortSignal(signal);
      if (error) throw error;
      return staffLecturerFinanceAccountsSchema.parse(data);
    },
    retry: false,
    staleTime: 30_000,
  });

/** Both date arguments for this RPC are inclusive. The optional token pins a fresh export to its session. */
export async function readStaffLecturerFinanceReport(
  lecturer: string,
  period: AnalyticsPeriod,
  { signal, accessToken }: { signal?: AbortSignal; accessToken?: string },
) {
  if (!lecturer || !analyticsUntil(period))
    throw new Error("invalid_lecturer_finance_selection");
  const request = db().rpc("staff_lecturer_finance_report", {
    p_lecturer_id: lecturer,
    p_from: period.from,
    p_until: period.through,
  });
  const authorized =
    accessToken === undefined
      ? request
      : request.setHeader("Authorization", `Bearer ${accessToken}`);
  const { data, error } = await (signal
    ? authorized.abortSignal(signal)
    : authorized);
  if (error) throw error;
  const report = staffLecturerFinanceReportSchema.parse(data);
  if (report.lecturer.id !== lecturer)
    throw new Error("unexpected_lecturer_finance_account");
  return report;
}

export const staffLecturerFinanceReportQuery = (
  actor: string,
  lecturer: string,
  period: AnalyticsPeriod,
) =>
  queryOptions({
    queryKey: [
      "lecturer-finance",
      actor,
      lecturer,
      period.from,
      period.through,
    ],
    queryFn: ({ signal }) =>
      readStaffLecturerFinanceReport(lecturer, period, { signal }),
    enabled: Boolean(lecturer && analyticsUntil(period)),
    retry: false,
    staleTime: 30_000,
  });
