import { saveBlob } from "../../lib/blob-download";
import {
  assignmentFinanceCsv,
  type Report,
} from "../../../frontend/shared/finance/assignment-finance-csv.ts";
export { assignmentFinanceCsv };

export function saveAssignmentFinanceExport(
  report: Report,
  format: "csv" | "json",
) {
  const json = format === "json";
  const blob = new Blob(
    [json ? JSON.stringify(report, null, 2) : assignmentFinanceCsv(report)],
    { type: json ? "application/json" : "text/csv;charset=utf-8" },
  );
  saveBlob(
    blob,
    `luminovia-assignment-settlement-${report.from}-${report.through}.${format}`,
  );
}
