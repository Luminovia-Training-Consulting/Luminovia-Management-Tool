import { getRuntimeBrand } from "../branding/runtime-brand";
import {
  calendarFile as snapshot,
  globalEventCalendarFile as publication,
  type CalendarExportEvent,
} from "../../../frontend/shared/calendar/ical.ts";
import type { GlobalEvent } from "./publications-schema";
export {
  calendarExportSchema,
  type CalendarExportEvent,
} from "../../../frontend/shared/calendar/ical.ts";

export function calendarFile(
  input: CalendarExportEvent[],
  name: string,
  generatedAt?: string,
) {
  return snapshot(input, name, generatedAt, getRuntimeBrand().shortName);
}

export function globalEventCalendarFile(
  event: GlobalEvent,
  name: string,
  generatedAt?: string,
) {
  return publication(event, name, generatedAt, getRuntimeBrand().shortName);
}
