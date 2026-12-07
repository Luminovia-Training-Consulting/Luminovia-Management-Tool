import type { CSSProperties } from "react";

/** Assign distinct hues before filtering or grouping so each visible record keeps its accent. */
export function courseCardAccents(records: Iterable<{ id: string }>) {
  const accents = new Map<string, CSSProperties & { "--course-hue": string }>();
  for (const { id } of records) {
    // A golden-angle step separates neighbours without cycling a short palette.
    accents.set(id, {
      "--course-hue": ((265 + accents.size * 137.508) % 360).toFixed(3),
    });
  }
  return accents;
}
