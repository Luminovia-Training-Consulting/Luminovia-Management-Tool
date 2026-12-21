/** Read and export a server-validated settlement journal for one exact period. */
import { saveBlob } from "../../lib/blob-download";
import {
  settlementJournalCsv,
  settlementJournalTotalsCsv,
  type SettlementJournalFile,
  type SettlementJournalFilter,
} from "../../../frontend/shared/finance/settlement-journal.ts";
export * from "../../../frontend/shared/finance/settlement-journal.ts";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import {
  settlementJournalPeriodSchema,
  settlementJournalSchema,
  type SettlementJournal,
  type SettlementJournalPeriod,
} from "./settlement-journal-schema";

export async function readSettlementJournal(period: SettlementJournalPeriod) {
  requireOnline();
  const request = settlementJournalPeriodSchema.parse(period);
  const { data, error } = await db().rpc(
    "accounting_settlement_with_expenses",
    request,
  );
  if (error) throw error;
  const report = settlementJournalSchema.parse(data);
  if (request.p_from !== report.from || request.p_to !== report.to)
    throw new Error("settlement_journal_period_mismatch");
  return report;
}

export function downloadSettlementJournal(
  report: SettlementJournal,
  format: SettlementJournalFile,
  filter: SettlementJournalFilter,
) {
  requireOnline();
  const json = format === "json";
  const totals = format === "totals_csv";
  const blob = new Blob(
    [
      json
        ? JSON.stringify(report, null, 2)
        : totals
          ? settlementJournalTotalsCsv(report)
          : settlementJournalCsv(report),
    ],
    { type: json ? "application/json" : "text/csv;charset=utf-8" },
  );
  const suffix = [
    filter.currency,
    filter.kind,
    filter.posting,
    totals && "totals",
  ]
    .filter(Boolean)
    .map((part) => `-${part}`)
    .join("");
  saveBlob(
    blob,
    `luminovia-settlement-journal-${report.from}-${report.to}${suffix}.${json ? "json" : "csv"}`,
  );
}
