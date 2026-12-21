import { DateTime } from 'luxon'
import { z } from 'zod'
import type { ScopedRpc } from './scoped-rpc'
import type { Allocation } from './orders'
import type { Retry } from './job-management'
export function teachingDays(assignment: Allocation, zone: string, now = Date.now()) {
  const days = new Map<string, { date: string; label: string; session: string }>()
  for (const slot of assignment.assignment_sessions) {
    if (slot.claim_id !== assignment.id || slot.released_at || Date.parse(slot.starts_at) <= now) continue
    const dateTime = DateTime.fromISO(slot.starts_at, { zone })
    const date = dateTime.toISODate()
    if (date && !days.has(date))
      days.set(date, {
        date,
        label: dateTime.setLocale('de').toLocaleString(DateTime.DATE_HUGE),
        session: slot.id,
      })
  }
  return [...days.values()].sort((a, b) => a.date.localeCompare(b.date))
}
const receipt = z.object({
  job_id: z.uuid(),
  released_sessions: z.number().int().positive(),
  teaching_date: z.iso.date(),
})
export async function reportIllness(
  rpc: ScopedRpc,
  assignment: Allocation,
  zone: string,
  day: string,
  key: Retry,
) {
  const entry = teachingDays(assignment, zone).find((item) => item.date === day)
  if (!entry || assignment.status !== 'confirmed') throw new Error('missing_session')
  const args = { p_claim_id: assignment.id, p_session_id: entry.session }
  const result = receipt.parse(await rpc('report_assignment_sick_day', { ...args, p_request_id: key(args) }))
  if (result.teaching_date !== day) throw new Error('conflict')
  return result
}
