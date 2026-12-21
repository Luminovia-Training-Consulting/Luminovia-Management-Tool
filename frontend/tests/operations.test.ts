import { it, expect, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import type { AdminContext } from '../app/lib/admin'
import {
  archiveTopic,
  catalogue,
  importTopic,
  saveTopic,
  topicBlob,
  topicDraft,
  topicError,
  topicPreview,
  type TaxonomyTopic,
} from '../app/lib/topics'
import {
  listFollowups,
  taskScope,
  closeCourse,
  updateTask,
  type Review,
  type Task,
} from '../app/lib/closeout'
import {
  controlReport,
  confirmedFinance,
  trainingReport,
  validPeriod,
  setStart,
  escalate,
  acknowledge,
  type TrainingIssue,
  type StartPlan,
} from '../app/lib/control'
const id = '86027c97-4536-4518-878d-37aaf37a3c30',
  other = '72965a78-2499-4edd-bddc-4c885caaa430'
function fixture(...permissions: string[]) {
  const session = { user: { id }, access_token: 'fixture' } as Session
  const replies: Record<string, unknown> = {}
  const header = vi.fn().mockReturnThis()
  const rpc = vi.fn((...[key]: [string, unknown]) => ({
    setHeader: header,
    abortSignal: async () => ({ data: replies[key] }),
  }))
  const auth = vi.fn().mockResolvedValue({ data: { session } })
  const client = { auth: { getSession: auth }, rpc } as unknown as SupabaseClient
  const ctx: AdminContext = {
    session,
    client,
    permissions,
    roles: ['admin'],
    zone: 'Europe/Berlin',
    signal: new AbortController().signal,
  }
  return { ctx, replies, rpc, header, auth }
}
const topic: TaxonomyTopic = {
  id,
  version: 4,
  label_de: 'Fertigung',
  label_en: 'Production',
  kind: 'topic',
  aliases: ['Werkzeug'],
  description_de: 'A',
  description_en: 'B',
  archived_at: null,
  parent_id: other,
  related_courses: [{ id, title: 'Vertraulich' }],
}
it('exports only the six active import fields and reuses the preview receipt after missing confirmation', async () => {
  const { ctx, replies, rpc, header } = fixture('taxonomy.manage')
  const blob = topicBlob([topic, { ...topic, archived_at: '2025-01-01' }])
  expect(await blob.text()).not.toContain('Vertraulich')
  const rows = await topicPreview(new File([blob], 'test.json'))
  expect(rows).toHaveLength(1)
  const row = rows[0]!
  expect(row.payload).toMatchObject({ parent_id: null, aliases: ['Werkzeug'] })
  await expect(importTopic(ctx, row)).rejects.toThrow('IMPORT_UNCONFIRMED')
  replies.import_table_row = true
  await importTopic(ctx, row)
  expect(rpc.mock.calls[0]).toEqual(rpc.mock.calls[1])
  expect(header).toHaveBeenCalledWith('Authorization', 'Bearer fixture')
})
it('keeps literal CSV records and row numbers across blank lines', async () => {
  const file = new File(
    [
      'label_de;label_en;kind;aliases;description_de;description_en\n;;;;;\nPlan;Planning;topic;"A, a";"Feld; 1";text',
    ],
    'taxonomy.csv',
  )
  expect(await topicPreview(file)).toMatchObject([
    { rowNumber: 3, payload: { label_de: 'Plan', aliases: ['a'], description_de: 'Feld; 1' } },
  ])
})
it('prevents silent alias changes and identifies the failing row', async () => {
  expect(() => topicBlob([{ ...topic, aliases: ['name, title'] }])).toThrow('JSON_ALIAS_SEPARATOR')
  const values = JSON.parse(await topicBlob([topic]).text())
  const file = new File([JSON.stringify([...values, { ...values[0], kind: 'no' }])], 'test.json')
  expect(await topicPreview(file).catch(topicError)).toBe('JSON_CELL · Zeile 2 · kind')
})
it('allows active catalogue reads only without manage permission', async () => {
  const { ctx, replies, rpc } = fixture()
  replies.taxonomy_catalogue = [topic]
  expect(await catalogue(ctx, '', '', false)).toEqual([topic])
  await expect(catalogue(ctx, '', '', true)).rejects.toThrow('denied')
  await expect(archiveTopic(ctx, topic)).rejects.toThrow('denied')
  await expect(saveTopic(ctx, topic, topicDraft(topic))).rejects.toThrow('denied')
  expect(rpc).toHaveBeenCalledTimes(1)
})
it('pins versioned edits, rejecting mismatched IDs or expired sessions', async () => {
  const { ctx, replies, rpc, auth } = fixture('taxonomy.manage')
  replies.save_taxonomy_topic = other
  await expect(saveTopic(ctx, topic, topicDraft(topic))).rejects.toThrow('changed')
  expect(rpc).toHaveBeenCalledWith('save_taxonomy_topic', expect.objectContaining({ p_id: id, p_version: 4 }))
  auth.mockResolvedValue({ data: { session: null } })
  await expect(archiveTopic(ctx, topic)).rejects.toThrow('session_changed')
  expect(rpc).toHaveBeenCalledTimes(1)
})
const task: Task = {
  title: 'Prüfen',
  course_run_id: id,
  version: 7,
  state: 'open',
  can_update: true,
  time_zone: 'UTC',
  due_at: null,
}
it('keeps only valid operational escalations available when LMS is off', () => {
  expect(taskScope({ task: id }, false)).toBeNull()
  expect(taskScope({ escalation: 'broken' }, false)).toBeNull()
  expect(taskScope({ escalation: id }, false)).toEqual({ id, escalation: true })
  expect(taskScope({ task: id }, true)).toEqual({ id, escalation: false })
})
it('preserves microseconds on follow-up cursors and rejects a repeated page', async () => {
  const { ctx, replies, rpc } = fixture()
  const cursor = { at: '2027-01-01T10:00:00.018991Z', id }
  replies.course_closeout_followups = { items: [], next_cursor: cursor }
  await expect(listFollowups(ctx, cursor)).rejects.toThrow('cursor')
  expect(rpc).toHaveBeenCalledWith('course_closeout_followups', {
    p_limit: 30,
    p_before_id: id,
    p_before_at: cursor.at,
  })
})
it('requires can_update and the version returned by the server', async () => {
  const { ctx, replies, rpc } = fixture()
  await expect(updateTask(ctx, id, false, { ...task, can_update: false }, 'doing')).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  replies.set_course_closeout_followup_state = { ...task, state: 'doing' }
  await expect(updateTask(ctx, id, false, task, 'doing')).rejects.toThrow('changed')
  expect(rpc).toHaveBeenCalledWith('set_course_closeout_followup_state', {
    p_task_id: id,
    p_state: 'doing',
    p_version: 7,
  })
})
it('binds closeout to the reviewed token and eligible assignments only', async () => {
  const { ctx, replies, rpc } = fixture('courses.manage')
  const review: Review = {
    can_close: true,
    review_token: 'a'.repeat(32),
    confirmed_at: null,
    staff: [{ id, name: 'A' }],
    items: [{ kind: 'attendance', person: 'B', person_id: other, session_id: null, session_start: null }],
    followups: {},
  }
  await expect(closeCourse(ctx, id, review, { attendance: other })).rejects.toThrow('assignee')
  expect(rpc).not.toHaveBeenCalled()
  replies.confirm_course_closeout = { ...review, confirmed_at: '2027-01-15T12:10:00Z' }
  const saved = await closeCourse(ctx, id, review, { attendance: id, grade: other })
  expect(rpc).toHaveBeenCalledWith('confirm_course_closeout', {
    p_course_run_id: id,
    p_review_token: review.review_token,
    p_assignees: { attendance: id },
  })
  await expect(closeCourse(ctx, id, saved, {})).rejects.toThrow('denied')
})
const period = { from: '2027-01-01', until: '2027-04-04' }
const filters = { organisation: '', topic: '' }
it('validates exclusive 93-day periods and gates finance independently', async () => {
  const { ctx, rpc } = fixture('jobs.manage')
  expect(validPeriod(period)).toBe(true)
  expect(validPeriod({ ...period, until: '2027-04-05' })).toBe(false)
  await expect(controlReport({ ...ctx, permissions: [] }, period)).rejects.toThrow('denied')
  await expect(confirmedFinance(ctx, period)).rejects.toThrow('forecast_scope')
  await expect(trainingReport(ctx, period, filters)).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
})
it('keeps receivables hidden from course staff even if a projection includes them', async () => {
  const { ctx, replies } = fixture('jobs.manage', 'courses.manage')
  replies.training_control_center = {
    time_zone: 'Europe/Berlin',
    filters: { organisations: [], topics: [] },
    capacity: null,
    operations: null,
    receivables: { currencies: [], overdue: [] },
  }
  expect((await trainingReport(ctx, period, filters)).receivables).toBeNull()
})
it('rejects duplicate responsibility and sends exact version for eligible staff', async () => {
  const { ctx, rpc } = fixture('jobs.manage', 'courses.manage')
  const plan: StartPlan = {
    can_manage: true,
    staff: [{ id, name: 'X' }],
    items: [
      {
        id,
        title: 'Start',
        version: 3,
        status: 'pending',
        missing: [],
        starts_at: null,
        deadline: null,
        time_zone: 'UTC',
        responsible: null,
        responsible_id: null,
        backup: null,
        backup_id: null,
      },
    ],
  }
  await expect(setStart(ctx, plan, id, id, id)).rejects.toThrow('denied')
  await setStart(ctx, plan, id, id, '')
  expect(rpc).toHaveBeenCalledWith('set_course_start_responsibility', {
    p_course_run_id: id,
    p_responsible: id,
    p_version: 3,
    p_backup: null,
  })
})
it('checks ambiguous deadlines before escalation and binds acknowledgment to the fingerprint', async () => {
  const { ctx, rpc } = fixture('jobs.manage', 'courses.manage')
  const issue: TrainingIssue = {
    run_id: id,
    title: 'Kurs',
    starts_at: '2099-12-01T00:00:00Z',
    acknowledged: false,
    code: 'qualification',
    fingerprint: 'b'.repeat(32),
  }
  await expect(
    escalate(ctx, issue, period, filters, 'Europe/Berlin', [{ id, name: 'A' }], {
      assignee: id,
      reason: 'Hilfe',
      deadline: '2099-10-25T02:30',
    }),
  ).rejects.toThrow('deadline')
  await acknowledge(ctx, issue)
  expect(rpc).toHaveBeenCalledWith('acknowledge_training_issue', {
    p_run_id: id,
    p_issue: 'qualification',
    p_fingerprint: issue.fingerprint,
    p_acknowledged: true,
  })
})
