import { z } from 'zod'
import type { RecurrenceRule } from '../../shared/calendar/recurrence'
import { preparePersonalSeries, type PersonalSeriesPayload } from '../../shared/calendar/personal-series'
import {
  cancelledPersonalSeriesCount,
  createPersonalSeriesInput,
  personalSeriesReceipt,
} from '../../shared/calendar/personal-series-schema'
import type { Appointment } from './agenda'
import { meetingHref, type AppointmentDraft } from './agenda-command'
import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'

export function seriesDefaults() {
  return {
    frequency: '' as '' | RecurrenceRule['frequency'],
    interval: '1',
    end: 'count',
    count: '4',
    until: '',
    monthlyPattern: 'day-of-month' as 'weekday' | 'day-of-month',
    weekdays: [] as number[],
  }
}
export type SeriesDraft = ReturnType<typeof seriesDefaults>
export function seriesPreview(data: AppointmentDraft, rule: SeriesDraft, zone: string) {
  const title = data.title.trim(),
    meeting = data.meeting.trim()
  if (!title || !rule.frequency || (meeting && !meetingHref(meeting))) throw new Error('invalid_fields')
  return preparePersonalSeries(
    {
      title,
      description: data.description,
      meeting_url: meeting,
      time_zone: zone,
      starts_at: data.start,
      ends_at: data.end,
    },
    {
      frequency: rule.frequency,
      interval: Number(rule.interval),
      end:
        rule.end === 'until'
          ? { type: 'until', date: rule.until }
          : { type: 'count', count: Number(rule.count) },
      monthlyPattern: rule.monthlyPattern,
      weekdays: rule.weekdays.length ? rule.weekdays : undefined,
    },
  )
}
export async function saveSeries(ctx: TemplateContext, rows: PersonalSeriesPayload, key: string) {
  const result = personalSeriesReceipt.parse(
    await courseRpc(ctx, 'create_my_personal_event_series', {
      p_request_id: z.uuid().parse(key),
      ...createPersonalSeriesInput.parse(rows),
    }),
  )
  if (result.created !== rows.p_occurrences.length) throw new Error('unconfirmed')
  return result
}
export async function cancelSeries(ctx: TemplateContext, item: Appointment) {
  if (
    !item.personal?.series ||
    item.personal.owner !== ctx.session.user.id ||
    item.published ||
    item.job ||
    item.run
  )
    throw new Error('denied')
  return cancelledPersonalSeriesCount.parse(
    await courseRpc(ctx, 'cancel_my_future_personal_events', {
      p_series_id: z.uuid().parse(item.personal.series),
    }),
  )
}
