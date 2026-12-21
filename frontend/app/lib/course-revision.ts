import type { z } from "zod";
import {
  courseSeriesResult,
  courseSeriesPattern,
} from "../../shared/courses/course-series-schema";
import {
  courseSeriesSnapshot,
  courseSeriesRevisionRequest,
} from "../../shared/courses/course-series-revision-schema";
import { courseSeriesSessions } from "../../shared/courses/course-series-schedule";
import { courseRpc } from "./course-request";
import type { TemplateContext } from "./template-library";

export type Snapshot = NonNullable<z.infer<typeof courseSeriesSnapshot>>;
export type Revision = z.infer<typeof courseSeriesRevisionRequest>;
export type Conflict = z.infer<typeof courseSeriesResult>["conflicts"][number];

export async function readSeries(ctx: TemplateContext, id: string) {
  const series = courseSeriesSnapshot.parse(
    await courseRpc(ctx, "course_series_for_run", { p_course_id: id }),
  );
  if (
    series &&
    (!series.runs.some((run) => run.id === id) ||
      new Set(series.runs.map((run) => run.id)).size !== series.runs.length)
  )
    throw new Error("series_scope");
  return series;
}

export function editPatterns(series: Snapshot) {
  return series.runs.map(({ id, pattern }) => ({
    id,
    selected: false,
    first_day: pattern?.first_day ?? "",
    days: String(pattern?.days ?? 1),
    start: pattern?.start ?? "09:00",
    end: pattern?.end ?? "17:00",
    weekdays: [...(pattern?.weekdays ?? [1, 2, 3, 4, 5])],
    excluded_dates: pattern?.excluded_dates ?? "",
  }));
}

export function revisionRequest(
  series: Snapshot,
  id: string,
  edits: ReturnType<typeof editPatterns>,
) {
  const changes = edits.flatMap(({ id, selected, ...fields }) => {
    if (!selected) return [];
    if (!series.runs.some((run) => run.id === id && run.editable))
      throw new Error("locked");
    const pattern = courseSeriesPattern.parse({
      ...fields,
      days: Number(fields.days),
    });
    const sessions = courseSeriesSessions({
      ...pattern,
      zone: series.time_zone,
      firstDay: pattern.first_day,
      excludedDates: pattern.excluded_dates,
    });
    return [{ id, pattern, sessions }];
  });
  return courseSeriesRevisionRequest.parse({
    p_course_id: id,
    p_revision: series.revision,
    p_changes: changes,
    p_confirm: false,
  });
}

export async function reviseSeries(
  ctx: TemplateContext,
  body: Revision,
  confirm: boolean,
) {
  const request = courseSeriesRevisionRequest.parse({
    ...body,
    p_confirm: confirm,
  });
  const result = courseSeriesResult.parse(
    await courseRpc(ctx, "revise_course_series", request),
  );
  const expected = confirm && !result.conflicts.length ? request.p_changes : [];
  if (
    result.run_ids.length !== expected.length ||
    new Set(result.run_ids).size !== expected.length ||
    result.run_ids.some((id) => !expected.some((item) => item.id === id)) ||
    result.conflicts.some(
      (c) =>
        c.session_no > (request.p_changes[c.run_no - 1]?.sessions.length ?? 0),
    )
  )
    throw new Error("revision_receipt");
  return result;
}
