import { maxAttendanceImportRows } from "../features/learning/attendance-schema";

const limit = 1024 * 1024;
export class TableJsonError extends Error {
  constructor(
    readonly code:
      | "JSON_SIZE"
      | "JSON_ROWS"
      | "JSON_COLUMNS"
      | "JSON_CELL"
      | "JSON_ENCODING",
    readonly row = 1,
    readonly column?: string,
  ) {
    super(code);
  }
}

function checkCount(rows: unknown): asserts rows is unknown[] {
  if (
    !Array.isArray(rows) ||
    !rows.length ||
    rows.length > maxAttendanceImportRows
  )
    throw new TableJsonError("JSON_ROWS");
}

function cell(value: unknown, row: number, column: string) {
  if (typeof value !== "string" || value.includes("\0"))
    throw new TableJsonError("JSON_CELL", row, column);
  return value;
}

/** Literal strings retain leading zeros, dates, phone prefixes and line breaks. */
export function tableJsonBlob(
  columns: readonly string[],
  values: readonly (readonly string[])[],
) {
  checkCount(values);
  const records = values.map((cells, index) => {
    if (cells.length !== columns.length || !cells.some(Boolean))
      throw new TableJsonError("JSON_COLUMNS", index + 1);
    return Object.fromEntries(
      columns.map((name, i) => [name, cell(cells[i], index + 1, name)]),
    );
  });
  const blob = new Blob([JSON.stringify(records, null, 2) + "\n"], {
    type: "application/json",
  });
  if (blob.size > limit) throw new TableJsonError("JSON_SIZE");
  return blob;
}

/** Only accept the current template. Never pass arbitrary JSON keys into a write. */
export async function readTableJson(file: File, headers: readonly string[]) {
  if (file.size > limit) throw new TableJsonError("JSON_SIZE");
  const bytes = await file.arrayBuffer();
  let source: string;
  try {
    source = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    throw new TableJsonError("JSON_ENCODING");
  }
  const records: unknown = JSON.parse(source);
  checkCount(records);
  return records.map((record, index) => {
    const rowNumber = index + 1;
    if (
      !record ||
      typeof record !== "object" ||
      Array.isArray(record) ||
      Object.keys(record).length !== headers.length
    )
      throw new TableJsonError("JSON_COLUMNS", rowNumber);
    const columns = headers.map((header) => {
      if (!Object.hasOwn(record, header))
        throw new TableJsonError("JSON_COLUMNS", rowNumber, header);
      return cell(
        (record as Record<string, unknown>)[header],
        rowNumber,
        header,
      );
    });
    if (!columns.some(Boolean))
      throw new TableJsonError("JSON_COLUMNS", rowNumber);
    return { rowNumber, columns };
  });
}
