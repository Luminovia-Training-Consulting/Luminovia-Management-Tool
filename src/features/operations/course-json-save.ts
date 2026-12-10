import { saveBlob } from "../../lib/blob-download";

/** Save the reviewed JSON with the caller's portable filename. */
export function downloadCourseJson(value: unknown, filename: string) {
  saveBlob(
    new Blob([JSON.stringify(value, null, 2) + "\n"], {
      type: "application/json",
    }),
    filename,
  );
}
