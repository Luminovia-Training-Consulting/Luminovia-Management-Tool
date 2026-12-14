import { exactAmount, exactCents } from "../../lib/exact-money";
import { dashboardFinancialSummarySchema } from "./financial-summary-schema";
import type { z } from "zod";

type Summary = z.infer<typeof dashboardFinancialSummarySchema>[number];
function cents(value: number) {
  const scaled = exactCents(value);
  if (scaled === null)
    throw new Error("invalid_dashboard_amount");
  return scaled;
}
function amount(value: number) {
  const total = exactAmount(value);
  if (total === null)
    throw new Error("invalid_dashboard_total");
  return total;
}

/** Fold a complete authorised snapshot before it enters the query cache.
 * Preserve server ordering, never combine different roles or company IDs. */
export function dashboardTotals(input: unknown): Summary[] {
  const rows = dashboardFinancialSummarySchema.parse(input);
  const groups = new Map<
    string,
    { first: Summary; fee: number; gross: number }
  >();
  for (const row of rows) {
    if (row.kind !== rows[0].kind) throw new Error("mixed_dashboard_scopes");
    const key = row.currency + ":" + (row.organisation_id ?? "");
    let group = groups.get(key);
    if (!group) {
      group = { first: row, fee: 0, gross: 0 };
      groups.set(key, group);
    }
    if (group.first.organisation_name !== row.organisation_name)
      throw new Error("inconsistent_dashboard_company");
    group.fee += cents(row.amount);
    group.gross += cents(row.accepted_gross ?? 0);
    if (!Number.isSafeInteger(group.fee) || !Number.isSafeInteger(group.gross))
      throw new Error("invalid_dashboard_total");
  }
  return Array.from(groups.values(), ({ first, fee, gross }) =>
    first.kind === "platform"
      ? { ...first, amount: amount(fee), accepted_gross: amount(gross) }
      : { ...first, amount: amount(fee) },
  );
}
