import type { AttendanceRow } from "./attendance-api";
import {
  attendanceCsvHeader,
  maxAttendanceImportRows,
  validateAttendanceRows,
  type AttendanceImportSession,
} from "./attendance-import";
import { readSpreadsheetXlsx } from "../../../frontend/shared/operations/table-xlsx.ts";
import { spreadsheetXlsxTemplate } from "../../../frontend/shared/spreadsheet.ts";
export { readSpreadsheetXlsx, spreadsheetXlsxTemplate };
export async function readAttendanceXlsx(
  file: File,
  current: AttendanceRow[],
  session?: AttendanceImportSession,
) {
  return validateAttendanceRows(
    await readSpreadsheetXlsx(file, attendanceCsvHeader.split(",")),
    current,
    session,
  );
}

export function attendanceXlsxTemplate(
  rows: readonly Pick<AttendanceRow, "user_id" | "name">[],
): Promise<Blob> {
  return spreadsheetXlsxTemplate(
    attendanceCsvHeader.split(","),
    rows
      .slice(0, maxAttendanceImportRows)
      .map(({ user_id, name }) => [user_id, name]),
  );
}
