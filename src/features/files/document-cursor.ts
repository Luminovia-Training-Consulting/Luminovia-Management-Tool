import { compareInstantPoints, parseInstantPoint } from "../../lib/dates";

export class InvalidDocumentCursor extends Error {}

type Cursor = { at: string; id: string };

/** Both document readers seek by descending (created_at, id). Check only
 * page boundaries, preserving PostgreSQL microseconds even across offsets. */
export function assertDocumentProgress(previous: Cursor | null, next: Cursor) {
  const end = parseInstantPoint(next.at);
  const start = previous && parseInstantPoint(previous.at);
  if (next.id && end) {
    if (!previous) return;
    if (start && previous.id !== next.id) {
      const elapsed = compareInstantPoints(start, end);
      if (elapsed > 0 || (elapsed === 0 && next.id < previous.id)) return;
    }
  }
  throw new InvalidDocumentCursor("document_cursor_did_not_advance");
}
