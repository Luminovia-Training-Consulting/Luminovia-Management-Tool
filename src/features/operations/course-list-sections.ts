import type { CoursePhase } from "../learning/course-phase";

const sectionOrder = [
  "planning",
  "current",
  "upcoming",
  "unscheduled",
  "completed",
  "archived",
] as const;

export type CourseSection = (typeof sectionOrder)[number];

/** Partition the chronologically sorted matches before paging. Unpublished
 * templates have a schedule for filtering but must not be mistaken for delivered courses. */
export function courseListSections<
  T extends { phase: CoursePhase; status: string },
>(
  matches: readonly T[],
  limits: Partial<Record<CourseSection, number>>,
  batchSize: number,
) {
  const groups = new Map<CourseSection, T[]>();
  for (const entry of matches) {
    const key =
      entry.status === "archived" || entry.status === "planning"
        ? entry.status
        : entry.phase;
    const group = groups.get(key);
    if (group) group.push(entry);
    else groups.set(key, [entry]);
  }
  return sectionOrder.flatMap((key) => {
    const group = groups.get(key);
    return group
      ? [
          {
            key,
            total: group.length,
            entries: group.slice(0, limits[key] ?? batchSize),
          },
        ]
      : [];
  });
}
