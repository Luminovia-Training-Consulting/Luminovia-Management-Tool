/** Calendar-day grouping uses the reader's zone, never the sender device's clock. */
import { DateTime } from "luxon";

export function messageDay(iso: string, zone: string): string {
  const day = DateTime.fromISO(iso, { setZone: true })
    .setZone(zone)
    .toISODate();
  if (!day) throw new RangeError("Invalid message timestamp or time zone");
  return day;
}

/** Format all separators in the same display zone and locale with one ICU formatter. */
export function messageDayLabelFormatter(zone: string, language: string) {
  const formatter = new Intl.DateTimeFormat(language, {
    dateStyle: "full",
    timeZone: zone,
  });
  return (iso: string) => formatter.format(new Date(iso));
}
