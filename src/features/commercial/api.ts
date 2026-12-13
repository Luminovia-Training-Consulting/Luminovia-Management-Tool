/**
 * Contract/finance queries and local export preparation for authorized records. Scope parameters
 * request a projection rather than granting access; keep original currencies separate and
 * protect CSV cells against formula execution.
 */
import type { CurrencyCode } from "../../lib/currencies.ts";
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { readDirectoryPages, throwPagedReadError } from "../../lib/paged-read";
import {
  financeEarningsExportSchema,
  invoiceHistoryCursorSchema,
  invoiceHistoryFiltersSchema,
  invoiceHistoryOverviewSchema,
  invoiceRecordsSchema,
} from "../developer-api/commercial-records-contract";
import { db } from "../../lib/supabase";
import {
  financePendingInvoiceExceptionsSchema,
  invoiceExceptionOptionsSchema,
  myInvoiceExceptionsSchema,
} from "./invoice-exception-schema";
import {
  invoiceSeriesOptionsSchema,
  invoiceSeriesRecordsSchema,
} from "./invoice-series-schema";
import { invoiceSeriesCorrectionsSchema } from "./invoice-series-correction-schema";
import type {
  CommercialAccess,
  CommercialPerson,
  ContractRecord,
  EarningRecord,
  InvoicePayment,
  InvoiceRecord,
  InvoiceReviewCandidate,
  InvoiceReviewCase,
} from "./types";

/** Shared actor-scoped commercial query prefixes for targeted invalidation. */
export const commercialKeys = {
  access: (actor: string) => ["commercial-access", actor] as const,
  contracts: (actor: string) => ["contracts", actor] as const,
  finance: (actor: string) => ["finance", actor] as const,
};
/** Read the commercial_access server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const commercialAccessQuery = (actor: string) =>
  queryOptions({
    queryKey: commercialKeys.access(actor),
    queryFn: async () => {
      const { data, error } = await db().rpc("commercial_access");
      if (error) throw error;
      return data as CommercialAccess;
    },
    staleTime: 1000,
  });
/** Read the commercial_people server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const commercialPeopleQuery = (actor: string) =>
  queryOptions({
    queryKey: ["commercial-people", actor],
    queryFn: async () => {
      const { data, error } = await db().rpc("commercial_people");
      if (error) throw error;
      return (data ?? []) as CommercialPerson[];
    },
  });
/** Check one target against the same server-authorized directory without transferring its other rows. */
export const commercialPersonEligibleQuery = (
  actor: string,
  personId: string,
) =>
  queryOptions({
    queryKey: ["commercial-people", actor, personId],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("commercial_people")
        .select("id")
        .eq("id", personId)
        .abortSignal(signal)
        .maybeSingle<{ id: string }>();
      if (error) throw error;
      return data?.id === personId;
    },
  });
/** Read the complete contract register within the selected native scope. */
export const contractsQuery = (
  actor: string,
  all: boolean,
  lecturer?: string,
) =>
  queryOptions({
    queryKey: [...commercialKeys.contracts(actor), all, lecturer ?? null],
    queryFn: ({ signal }) =>
      readDirectoryPages<ContractRecord>((from, to) => {
        signal.throwIfAborted();
        const request = db().rpc("contract_records", { p_all: all });
        // Each page retains the same native authorisation and person filter.
        const scoped = lecturer ? request.eq("user_id", lecturer) : request;
        return scoped
          .order("created_at", { ascending: false })
          .order("version", { ascending: false })
          .order("id")
          .range(from, to)
          .abortSignal(signal);
      }),
  });
/** Read the complete authorised selection or a single claim without a table row cap. */
export const earningsQuery = (actor: string, all: boolean, claimId?: string) =>
  queryOptions({
    queryKey: [
      ...commercialKeys.finance(actor),
      "earnings",
      all,
      claimId ?? null,
    ],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("finance_earnings_snapshot", {
          p_all: all,
          ...(claimId ? { p_claim_id: claimId } : {}),
        })
        .abortSignal(signal);
      if (error) throw error;
      if (!Array.isArray(data))
        throw new Error("finance_earnings_response_invalid");
      return data as EarningRecord[];
    },
  });
/** Fetch the full authorised CSV projection only for an explicit export. */
export async function collectEarningsExport(all: boolean, signal: AbortSignal) {
  signal.throwIfAborted();
  const { data, error } = await db()
    .rpc("finance_earnings_export", { p_all: all })
    .abortSignal(signal);
  if (error) throw error;
  return financeEarningsExportSchema.parse(data);
}

/** Read only the caller's cancelled/partial accepted blocks that require a finance review. */
export const invoiceReviewCandidatesQuery = (actor: string) =>
  queryOptions({
    queryKey: [...commercialKeys.finance(actor), "invoice-review-candidates"],
    queryFn: async () => {
      const { data, error } = await db().rpc("my_invoice_review_candidates");
      if (error) throw error;
      return (data ?? []) as InvoiceReviewCandidate[];
    },
  });
/** Read pending invoice-review cases only for current finance administrators. */
export const invoiceReviewCasesQuery = (actor: string, request?: string) =>
  queryOptions({
    queryKey: [
      ...commercialKeys.finance(actor),
      "invoice-review-cases",
      ...(request ? [request] : []),
    ],
    queryFn: async () => {
      const read = db().rpc("invoice_review_cases");
      const { data, error } = await (request ? read.eq("id", request) : read);
      if (error) throw error;
      return (data ?? []) as InvoiceReviewCase[];
    },
  });

export const invoiceExceptionOptionsQuery = (actor: string, request: string) =>
  queryOptions({
    queryKey: [...commercialKeys.finance(actor), "exception-options", request],
    queryFn: async () => {
      const { data, error } = await db().rpc("invoice_exception_options", {
        p_request_id: request,
      });
      if (error) throw error;
      return invoiceExceptionOptionsSchema.parse(data);
    },
    retry: false,
  });

export const myInvoiceExceptionsQuery = (actor: string) =>
  queryOptions({
    queryKey: [...commercialKeys.finance(actor), "my-exceptions"],
    queryFn: async () => {
      const { data, error } = await db().rpc("my_invoice_exceptions");
      if (error) throw error;
      return myInvoiceExceptionsSchema.parse(data);
    },
    retry: false,
  });
export const financePendingInvoiceExceptionsQuery = (actor: string) =>
  queryOptions({
    queryKey: [...commercialKeys.finance(actor), "pending-finance-approvals"],
    queryFn: async () => {
      const { data, error } = await db().rpc(
        "finance_pending_invoice_exceptions",
      );
      if (error) throw error;
      return financePendingInvoiceExceptionsSchema.parse(data);
    },
    retry: false,
  });
/** Preserve exact source receipts independently of the visible history page. */
export const invoiceRecordQuery = (actor: string, all: boolean, id: string) =>
  queryOptions({
    queryKey: [...commercialKeys.finance(actor), "invoice", all, id],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("invoice_record", { p_invoice_id: id, p_all: all })
        .abortSignal(signal);
      if (error) throw error;
      return (data ?? []) as InvoiceRecord[];
    },
  });

export type InvoiceHistoryFilters = z.infer<typeof invoiceHistoryFiltersSchema>;
type InvoiceHistoryCursor = z.infer<typeof invoiceHistoryCursorSchema>;
type InvoiceHistoryPage = {
  items: InvoiceRecord[];
  next_cursor: InvoiceHistoryCursor | null;
};

/** Look up one page. A null day keeps export cursors in immutable creation order. */
async function readInvoiceHistory(
  all: boolean,
  today: string | null,
  filters: InvoiceHistoryFilters,
  cursor: InvoiceHistoryCursor | null,
  signal: AbortSignal,
  pageSize: number,
) {
  const { data, error, status } = await db()
    .rpc("invoice_history", {
      p_all: all,
      p_today: today,
      p_filters: filters,
      p_cursor: cursor,
      p_limit: pageSize,
    })
    .abortSignal(signal);
  if (error) throwPagedReadError(error, status);
  const page = data as InvoiceHistoryPage | null;
  if (
    !page ||
    !Array.isArray(page.items) ||
    (page.next_cursor === null
      ? false
      : !invoiceHistoryCursorSchema.safeParse(page.next_cursor).success)
  )
    throw new Error("invoice_history_response_invalid");
  return page;
}

/** Visible history reads only the first page until the user asks for more. */
export const invoiceHistoryQuery = (
  actor: string,
  all: boolean,
  today: string,
  filters: InvoiceHistoryFilters,
) =>
  infiniteQueryOptions({
    queryKey: [
      ...commercialKeys.finance(actor),
      "invoice-history",
      all,
      today,
      filters,
    ],
    initialPageParam: null as InvoiceHistoryCursor | null,
    queryFn: ({ pageParam, signal }) =>
      readInvoiceHistory(all, today, filters, pageParam, signal, 40),
    getNextPageParam: (page) => page.next_cursor ?? undefined,
    staleTime: 10000,
  });

type InvoiceOverview = z.infer<typeof invoiceHistoryOverviewSchema>;

const invoiceSummaryFields = invoiceRecordsSchema.element
  .pick({
    status: true,
    currency: true,
    issued_on: true,
    labels: true,
    total_amount: true,
    paid_amount: true,
  })
  .strip();

function invoiceCents(amount: number) {
  const cents = Math.round(amount * 100);
  return Number.isSafeInteger(cents) && cents >= 0 && cents / 100 === amount
    ? cents
    : null;
}

/** Mirror invoice_history_overview only for a complete unfiltered, single
 * response. Multiple pages can come from different snapshots. Leave those,
 * malformed rows and unsafe monetary values to the server projection.
 */
export function completeInvoiceOverview(
  pages: InvoiceHistoryPage[],
): InvoiceOverview | null {
  if (pages.length !== 1 || pages[0].next_cursor !== null) return null;
  return invoiceTotals(pages[0].items);
}

type InvoiceInput = z.infer<typeof invoiceSummaryFields> & { id: string };

function invoiceTotals(rows: InvoiceInput[]): InvoiceOverview | null {
  type Amounts = { invoiced: number; paid: number; outstanding: number };
  const labels = new Set<string>();
  const byCurrency = new Map<CurrencyCode, Map<string, Amounts>>();
  const ids = new Set<string>();
  for (const invoice of rows) {
    if (!invoiceSummaryFields.safeParse(invoice).success || ids.has(invoice.id))
      return null;
    ids.add(invoice.id);
    for (const label of invoice.labels) labels.add(label);
    // SQL retains labels for unbounded dates but excludes their payments
    // and face values from both monthly and all-time amounts.
    if (invoice.issued_on === "infinity" || invoice.issued_on === "-infinity")
      continue;
    if (dateOrdinal(invoice.issued_on) === null) return null;
    const total = invoiceCents(invoice.total_amount);
    const paid = invoiceCents(invoice.paid_amount);
    if (total === null || paid === null) return null;
    const months =
      byCurrency.get(invoice.currency) ?? new Map<string, Amounts>();
    byCurrency.set(invoice.currency, months);
    const month = invoice.issued_on.slice(0, 7);
    const group = months.get(month) ?? { invoiced: 0, paid: 0, outstanding: 0 };
    // Payments already exclude reversed entries. Cash remains visible even
    // when the associated invoice has since been cancelled or rejected.
    group.paid += paid;
    if (invoice.status !== "cancelled" && invoice.status !== "rejected") {
      group.invoiced += total;
      group.outstanding += Math.max(0, total - paid);
    }
    months.set(month, group);
  }
  const units = (cents: number) =>
    `${Math.trunc(cents / 100)}.${String(cents % 100).padStart(2, "0")}`;
  const decimal = (amount: Amounts) => ({
    invoiced: units(amount.invoiced),
    paid: units(amount.paid),
    outstanding: units(amount.outstanding),
  });
  const result: InvoiceOverview = {
    labels: [...labels].sort(),
    months: [],
    totals: [],
  };
  for (const [currency, buckets] of [...byCurrency].sort(([a], [b]) =>
    a.localeCompare(b),
  )) {
    const total = { invoiced: 0, paid: 0, outstanding: 0 };
    for (const group of buckets.values()) {
      total.invoiced += group.invoiced;
      total.paid += group.paid;
      total.outstanding += group.outstanding;
    }
    if (!Object.values(total).every(Number.isSafeInteger)) return null;
    result.totals.push({ currency, ...decimal(total) });
    for (const [month, group] of [...buckets]
      .sort(([a], [b]) => a.localeCompare(b))
      .slice(-12)) {
      result.months.push({ currency, month, ...decimal(group) });
    }
  }
  return invoiceHistoryOverviewSchema.safeParse(result).data ?? null;
}

/** Full-scope totals and label options stay separate from the selected page. */
export const invoiceOverviewQuery = (actor: string, all: boolean) =>
  queryOptions({
    queryKey: [...commercialKeys.finance(actor), "invoice-overview", all],
    queryFn: async ({ signal }) => {
      // The paged overload limits rows before counting. Request the entire
      // authorised scope and cap the response only at the REST boundary.
      const limit = 1000;
      const snapshot = await db()
        .rpc("invoice_records", { p_all: all }, { count: "exact" })
        .select("id,status,currency,issued_on,labels,total_amount,paid_amount")
        .limit(limit)
        .abortSignal(signal);
      if (snapshot.error) throw snapshot.error;
      signal.throwIfAborted();
      if (
        Array.isArray(snapshot.data) &&
        snapshot.data.length === snapshot.count &&
        snapshot.data.length <= limit &&
        snapshot.data.every(
          (row) =>
            invoiceRecordsSchema.element.shape.id.safeParse(row?.id).success,
        )
      ) {
        const overview = invoiceTotals(snapshot.data);
        if (overview) return overview;
      }
      // A capped response must never appear as an all-time total.
      const { data, error } = await db()
        .rpc("invoice_history_overview", {
          p_all: all,
        })
        .abortSignal(signal);
      if (error) throw error;
      return invoiceHistoryOverviewSchema.parse(data);
    },
    staleTime: 10000,
  });

/** Drain the complete authorised selection only for a requested export. */
export async function collectInvoiceHistory(
  all: boolean,
  filters: InvoiceHistoryFilters,
  signal: AbortSignal,
) {
  const rows = new Map<string, InvoiceRecord>();
  const seenCursors = new Set<string>();
  let cursor: InvoiceHistoryCursor | null = null;
  do {
    signal.throwIfAborted();
    const page = await readInvoiceHistory(
      all,
      null,
      filters,
      cursor,
      signal,
      80,
    );
    for (const invoice of page.items) rows.set(invoice.id, invoice);
    cursor = page.next_cursor;
    if (cursor) {
      const key = JSON.stringify(cursor);
      if (seenCursors.has(key))
        throw new Error("invoice_history_cursor_repeated");
      seenCursors.add(key);
    }
  } while (cursor);
  return [...rows.values()];
}

/** Read the invoice_payments server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const paymentsQuery = (actor: string, invoice: string) =>
  queryOptions({
    queryKey: [...commercialKeys.finance(actor), "payments", invoice],
    queryFn: async () => {
      const { data, error } = await db().rpc("invoice_payments", {
        p_invoice_id: invoice,
      });
      if (error) throw error;
      return (data ?? []) as InvoicePayment[];
    },
  });

export { csvCell, csvText, downloadCsv } from "../../lib/csv";

type EarningAmounts = Record<EarningRecord["stage"], number>;

const emptyEarningAmounts: EarningAmounts = {
  expected: 0,
  review: 0,
  completed: 0,
  invoiced: 0,
  paid: 0,
};

function earningAmountsFromCents({
  expected,
  review,
  completed,
  invoiced,
  paid,
}: EarningAmounts): EarningAmounts {
  return {
    expected: expected / 100,
    review: review / 100,
    completed: completed / 100,
    invoiced: invoiced / 100,
    paid: paid / 100,
  };
}

/** Sum fee states in integer cents per original currency, without mixing currencies. */
export function groupedEarnings(rows: EarningRecord[]) {
  const groups = new Map<CurrencyCode, EarningAmounts>();
  for (const row of rows) {
    const group = groups.get(row.currency) ?? { ...emptyEarningAmounts };
    group[row.stage] += Math.round(Number(row.total_amount) * 100);
    groups.set(row.currency, group);
  }
  return [...groups].map(([currency, group]) => ({
    currency,
    ...earningAmountsFromCents(group),
  }));
}

type InvoiceDueState =
  "early" | "half_term" | "due_soon" | "overdue" | "paid" | "inactive";

/** Parse a stored calendar date without applying a browser locale or timezone offset. */
function dateOrdinal(value: string): number | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return null;
  const [year, month, day] = value.split("-").map(Number);
  const ordinal = Date.UTC(year, month - 1, day);
  return new Date(ordinal).toISOString().slice(0, 10) === value
    ? ordinal / 86400000
    : null;
}

/** Classify the due term at the supplied local calendar day; partial balances remain unpaid. */
export function invoiceDueState(
  invoice: Pick<
    InvoiceRecord,
    "issued_on" | "due_on" | "status" | "total_amount" | "paid_amount"
  >,
  today: string,
): InvoiceDueState {
  if (invoice.status === "cancelled" || invoice.status === "rejected")
    return "inactive";
  const totalCents = Math.max(
    0,
    Math.round(Number(invoice.total_amount) * 100),
  );
  const paidCents = Math.max(0, Math.round(Number(invoice.paid_amount) * 100));
  if (invoice.status === "paid" || (totalCents > 0 && paidCents >= totalCents))
    return "paid";
  const issueOrdinal = dateOrdinal(invoice.issued_on),
    dueOrdinal = dateOrdinal(invoice.due_on),
    todayOrdinal = dateOrdinal(today);
  if (issueOrdinal === null || dueOrdinal === null || todayOrdinal === null)
    return "inactive";
  if (todayOrdinal > dueOrdinal) return "overdue";
  if (dueOrdinal - todayOrdinal <= 7) return "due_soon";
  const termDays = dueOrdinal - issueOrdinal,
    elapsedDays = todayOrdinal - issueOrdinal;
  return termDays > 0 && elapsedDays * 2 >= termDays ? "half_term" : "early";
}

/** Order actionable overdue/due-soon invoices before later, paid or inactive records. */
export function invoicesDueFirst(rows: InvoiceRecord[], today: string) {
  const priority: Record<InvoiceDueState, number> = {
    overdue: 0,
    due_soon: 1,
    half_term: 2,
    early: 3,
    paid: 4,
    inactive: 5,
  };
  return rows
    .map((invoice, index) => ({
      invoice,
      index,
      state: invoiceDueState(invoice, today),
    }))
    .sort(
      (left, right) =>
        priority[left.state] - priority[right.state] ||
        left.invoice.due_on.localeCompare(right.invoice.due_on) ||
        left.index - right.index,
    )
    .map(({ invoice }) => invoice);
}

export type MonthlyEarningsTrend = EarningAmounts & {
  currency: CurrencyCode;
  month: string;
};

/** Aggregate the authorized earnings projection into IANA-zone month buckets without combining currencies. */
export function monthlyEarningsTrend(
  rows: EarningRecord[],
  zone: string,
): MonthlyEarningsTrend[] {
  const formatter = new Intl.DateTimeFormat("en", {
    timeZone: zone,
    year: "numeric",
    month: "2-digit",
  });
  const groups = new Map<string, MonthlyEarningsTrend>();
  for (const row of rows) {
    const timestamp = Date.parse(row.ends_at ?? row.starts_at ?? "");
    if (!Number.isFinite(timestamp)) continue;
    const parts = formatter.formatToParts(new Date(timestamp)),
      year = parts.find((part) => part.type === "year")?.value,
      month = parts.find((part) => part.type === "month")?.value;
    if (!year || !month) continue;
    const monthKey = `${year}-${month}`,
      key = `${row.currency}:${monthKey}`;
    const group = groups.get(key) ?? {
      currency: row.currency,
      month: monthKey,
      ...emptyEarningAmounts,
    };
    group[row.stage] += Math.round(Number(row.total_amount) * 100);
    groups.set(key, group);
  }
  return [...groups.values()]
    .sort(
      (left, right) =>
        left.currency.localeCompare(right.currency) ||
        left.month.localeCompare(right.month),
    )
    .map(({ currency, month, ...group }) => ({
      currency,
      month,
      ...earningAmountsFromCents(group),
    }));
}

/** Aggregate company invoice volumes by issue month while retaining received payments separately. */
export type MonthlyInvoiceTrend = {
  currency: CurrencyCode;
  month: string;
  invoiced: number;
  paid: number;
  outstanding: number;
};

/** Normalize unique comma-separated labels; reject oversized or control-character input. */
export function parseInvoiceLabels(value: string) {
  const labels = [
    ...new Set(
      value
        .split(",")
        .map((label) => label.trim())
        .filter(Boolean),
    ),
  ];
  if (
    labels.length > 10 ||
    labels.some(
      (label) =>
        label.length > 50 ||
        Array.from(label).some(
          (char) => char.charCodeAt(0) < 32 || char.charCodeAt(0) === 127,
        ),
    )
  )
    throw new Error("labels_invalid");
  return labels;
}

export const invoiceSeriesRecordsQuery = (actor: string, all: boolean) =>
  queryOptions({
    queryKey: [...commercialKeys.finance(actor), "invoice-series", all],
    queryFn: async () => {
      const { data, error } = await db().rpc("invoice_series_records", {
        p_all: all,
      });
      if (error) throw error;
      return invoiceSeriesRecordsSchema.parse(data);
    },
    retry: false,
  });

export const invoiceSeriesOptionsQuery = (actor: string, claimId: string) =>
  queryOptions({
    queryKey: [
      ...commercialKeys.finance(actor),
      "invoice-series-options",
      claimId,
    ],
    queryFn: async () => {
      const { data, error } = await db().rpc("invoice_series_options", {
        p_claim_id: claimId,
      });
      if (error) throw error;
      return invoiceSeriesOptionsSchema.parse(data);
    },
    retry: false,
  });

export const invoiceSeriesCorrectionsQuery = (
  actor: string,
  claimId: string | null,
  all: boolean,
) =>
  queryOptions({
    queryKey: [
      ...commercialKeys.finance(actor),
      "invoice-series-corrections",
      claimId,
      all,
    ],
    queryFn: async () => {
      const { data, error } = await db().rpc("invoice_series_corrections", {
        p_claim_id: claimId,
        p_all: all,
      });
      if (error) throw error;
      return invoiceSeriesCorrectionsSchema.parse(data);
    },
    retry: false,
  });
