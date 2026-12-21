import type { z } from "zod";

import { zonedInstant } from "../courses/dates";
import { expandRecurrence, type RecurrenceRule } from "./recurrence";

import {
  createPersonalSeriesInput,
  personalSeriesLimit,
} from "./personal-series-schema";

export type PersonalSeriesPayload = z.output<typeof createPersonalSeriesInput>;

export function preparePersonalSeries(
  values: {
    title: string;
    description: string;
    meeting_url: string;
    time_zone: string;
    starts_at: string;
    ends_at: string;
  },
  rule: RecurrenceRule,
): PersonalSeriesPayload {
  const slots = expandRecurrence(
    { starts_at: values.starts_at, ends_at: values.ends_at },
    values.time_zone,
    rule,
    personalSeriesLimit,
  );
  let previousEnd = -Infinity;
  const instants = slots.map((slot) => {
    const start = zonedInstant(slot.starts_at, values.time_zone);
    const end = zonedInstant(slot.ends_at, values.time_zone);
    if (
      !start ||
      !end ||
      Date.parse(end) <= Date.parse(start) ||
      Date.parse(start) < previousEnd
    )
      throw new RangeError("Invalid or overlapping recurring appointment");
    previousEnd = Date.parse(end);
    return { starts_at: start, ends_at: end };
  });
  return createPersonalSeriesInput.parse({
    p_title: values.title,
    p_description: values.description,
    p_meeting_url: values.meeting_url,
    p_time_zone: values.time_zone,
    p_occurrences: instants,
  });
}
