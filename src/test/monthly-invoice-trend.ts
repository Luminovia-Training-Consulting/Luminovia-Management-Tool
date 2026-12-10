import { DateTime } from "luxon";
import type { MonthlyInvoiceTrend } from "../features/commercial/api";
import type { InvoiceRecord } from "../features/commercial/types";

/** Model the invoice history RPC for tests using synthetic invoice rows. */
export function monthlyInvoiceTrend(
  rows: InvoiceRecord[],
): MonthlyInvoiceTrend[] {
  const groups = new Map<string, MonthlyInvoiceTrend>();
  for (const row of rows) {
    if (!DateTime.fromISO(row.issued_on).isValid) continue;
    const month = row.issued_on.slice(0, 7),
      key = `${row.currency}:${month}`;
    const group = groups.get(key) ?? {
      currency: row.currency,
      month,
      invoiced: 0,
      paid: 0,
      outstanding: 0,
    };
    const paidCents = Math.max(
        0,
        Math.round((Number(row.paid_amount) || 0) * 100),
      ),
      totalCents = Math.max(
        0,
        Math.round((Number(row.total_amount) || 0) * 100),
      ),
      active = row.status !== "rejected" && row.status !== "cancelled";
    group.paid += paidCents;
    if (active) {
      group.invoiced += totalCents;
      group.outstanding += Math.max(0, totalCents - paidCents);
    }
    groups.set(key, group);
  }
  return [...groups.values()]
    .sort(
      (left, right) =>
        left.currency.localeCompare(right.currency) ||
        left.month.localeCompare(right.month),
    )
    .map(({ currency, month, invoiced, paid, outstanding }) => ({
      currency,
      month,
      invoiced: invoiced / 100,
      paid: paid / 100,
      outstanding: outstanding / 100,
    }));
}
