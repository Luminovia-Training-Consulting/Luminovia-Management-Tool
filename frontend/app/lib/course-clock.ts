import { instant, localMinute } from './agenda-command'
export const localTime = (iso: string | null) => (iso ? localMinute(new Date(iso)) : '')
// Preserve the offset and seconds of an unchanged time, including repeated DST hours.
export function changedTime(value: string, original: string | null) {
  return value === localTime(original) ? original : value ? instant(value) : null
}
