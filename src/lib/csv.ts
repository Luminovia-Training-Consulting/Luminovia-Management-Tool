/** Shared spreadsheet serialization and downloads for authorized export rows. */
import { saveBlob } from "./blob-download";

import { csvText } from "../../frontend/shared/finance/csv.ts";
export { csvText, csvCell } from "../../frontend/shared/finance/csv.ts";

/** Download the authorized export rows and release the temporary Blob URL afterwards. */
export function downloadCsv(filename: string, rows: unknown[][]) {
  saveBlob(
    new Blob([csvText(rows)], { type: "text/csv;charset=utf-8" }),
    filename,
  );
}
