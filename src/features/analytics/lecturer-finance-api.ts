/** Actor-bound reads of individual lecturer finance. File exports repeat the native report read. */
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import { throwPagedReadError } from "../../lib/paged-read";
import { db } from "../../lib/supabase";
import { analyticsUntil, type AnalyticsPeriod } from "./period";
import {
  staffLecturerFinanceAccountsSchema,
  staffLecturerFinanceAssignmentPageSchema,
  staffLecturerFinanceReportSchema,
  type StaffLecturerFinanceAssignmentCursor,
  type StaffLecturerFinanceAssignmentPage,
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

type AssignmentAccess = { signal: AbortSignal; accessToken?: string };

/** Read the next authorised page with the same inclusive dates and actor as the report. */
async function readStaffLecturerFinanceAssignments(
  lecturer: string,
  period: AnalyticsPeriod,
  cursor: StaffLecturerFinanceAssignmentCursor | null,
  { signal, accessToken }: AssignmentAccess,
) {
  signal.throwIfAborted();
  if (!lecturer || !analyticsUntil(period))
    throw new Error("invalid_lecturer_finance_selection");
  const request = db().rpc("staff_lecturer_finance_assignments", {
    p_lecturer_id: lecturer,
    p_from: period.from,
    p_until: period.through,
    ...(cursor && {
      p_after_at: cursor.at,
      p_after_claim_id: cursor.claim_id,
    }),
  });
  const authorized =
    accessToken === undefined
      ? request
      : request.setHeader("Authorization", `Bearer ${accessToken}`);
  const { data, error, status } = await authorized.abortSignal(signal);
  signal.throwIfAborted();
  if (error) throwPagedReadError(error, status);
  const page = staffLecturerFinanceAssignmentPageSchema.parse(data);
  if (
    Boolean(page.summary) === Boolean(cursor) ||
    (page.next_cursor &&
      page.next_cursor.claim_id !== page.items.at(-1)?.claim_id)
  )
    throw new Error("invalid_lecturer_finance_assignment_page");
  return page;
}

/** List the first page with the report; a separate page read follows an explicit load-more action. */
export const staffLecturerFinanceAssignmentsQuery = (
  actor: string,
  lecturer: string,
  period: AnalyticsPeriod,
) =>
  infiniteQueryOptions({
    queryKey: [
      "lecturer-finance",
      actor,
      lecturer,
      period.from,
      period.through,
      "assignments",
    ],
    queryFn: ({ pageParam, signal }) =>
      readStaffLecturerFinanceAssignments(lecturer, period, pageParam, {
        signal,
      }),
    initialPageParam: null as StaffLecturerFinanceAssignmentCursor | null,
    getNextPageParam: (lastPage) => lastPage.next_cursor,
    enabled: Boolean(lecturer && analyticsUntil(period)),
    retry: false,
    staleTime: 30_000,
  });

/** Follow all pages for export, failing without releasing a file if the selection changes mid-read. */
export async function readAllStaffLecturerFinanceAssignments(
  lecturer: string,
  period: AnalyticsPeriod,
  access: AssignmentAccess,
): Promise<StaffLecturerFinanceAssignmentPage> {
  const first = await readStaffLecturerFinanceAssignments(
    lecturer,
    period,
    null,
    access,
  );
  const { summary } = first;
  if (!summary) throw new Error("missing_lecturer_finance_assignment_summary");
  const items: StaffLecturerFinanceAssignmentPage["items"] = [];
  const claims = new Set<string>();
  let page = first;
  for (;;) {
    for (const item of page.items) {
      if (claims.has(item.claim_id))
        throw new Error("changed_lecturer_finance_assignments");
      claims.add(item.claim_id);
      items.push(item);
    }
    if (!page.next_cursor) break;
    if (!page.items.length || items.length >= summary.assignments)
      throw new Error("invalid_lecturer_finance_assignment_cursor");
    page = await readStaffLecturerFinanceAssignments(
      lecturer,
      period,
      page.next_cursor,
      access,
    );
  }
  if (items.length !== summary.assignments)
    throw new Error("changed_lecturer_finance_assignments");
  return { items, summary, next_cursor: null };
}
