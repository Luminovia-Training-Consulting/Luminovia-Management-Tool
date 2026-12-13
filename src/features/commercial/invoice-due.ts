import type { InvoiceRecord } from "./types";

export function invoiceCents(amount: number) {
  const cents = Math.round(amount * 100);
  return Number.isSafeInteger(cents) && cents >= 0 && cents / 100 === amount
    ? cents
    : null;
}

type InvoiceDueState =
  "early" | "half_term" | "due_soon" | "overdue" | "paid" | "inactive";

/** Parse a stored calendar date without applying a browser locale or timezone offset. */
export function dateOrdinal(value: string): number | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return null;
  // Date.UTC interprets years 0–99 as 1900–1999. Parse the ISO year literally.
  if (value.startsWith("0000-")) return null;
  const ordinal = Date.parse(value + "T00:00:00Z");
  return Number.isFinite(ordinal) &&
    new Date(ordinal).toISOString().slice(0, 10) === value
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

export function canRankInvoice(row: InvoiceRecord) {
  const validDate = (date: string) =>
    date === "infinity" || date === "-infinity" || dateOrdinal(date) !== null;
  return (
    validDate(row.due_on) &&
    validDate(row.issued_on) &&
    invoiceCents(row.total_amount) !== null &&
    invoiceCents(row.paid_amount) !== null
  );
}

/** Preserve PostgreSQL date ordering, including retained unbounded dates. */
function compareDueDates(a: string, b: string) {
  if (a === b) return 0;
  if (a === "-infinity" || b === "infinity") return -1;
  if (b === "-infinity" || a === "infinity") return 1;
  return a < b ? -1 : 1;
}

/** Order actionable overdue/due-soon invoices before later, paid or inactive records. */
export function invoicesDueFirst<
  T extends Parameters<typeof invoiceDueState>[0],
>(rows: T[], today: string) {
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
        compareDueDates(left.invoice.due_on, right.invoice.due_on) ||
        left.index - right.index,
    )
    .map(({ invoice }) => invoice);
}
