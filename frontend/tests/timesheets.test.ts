import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { describe, expect, it, vi } from 'vitest'
import type { RequestContext } from '../app/lib/scoped-rpc'
import {
  defaultTimesheetPeriod,
  fetchTimesheetHistory,
  fetchTimesheets,
  formatTimesheetMinutes,
  fromLocalDatetimeInput,
  isValidTimesheetPeriod,
  manageTimesheet,
  saveTimesheet,
  timesheetCsvRows,
  timesheetError,
  timesheetSavePayloadSchema,
  toLocalDatetimeInput,
  type Timesheet,
} from '../app/lib/timesheets'

const id1 = 'a1000000-0000-4000-8000-000000000001'
const id2 = 'a1000000-0000-4000-8000-000000000002'
const id3 = 'a1000000-0000-4000-8000-000000000003'
const id4 = 'a1000000-0000-4000-8000-000000000004'
const id5 = 'a1000000-0000-4000-8000-000000000005'

function makeTimesheet(overrides: Partial<Timesheet> = {}): Timesheet {
  return {
    id: id1,
    session_id: id2,
    lecturer_id: id3,
    starts_at: '2026-12-01T08:00:00Z',
    ends_at: '2026-12-01T12:00:00Z',
    break_minutes: 30,
    note: 'Unterricht Block 1',
    state: 'draft',
    version: 1,
    reviewed_by: null,
    reviewed_at: null,
    review_note: '',
    created_at: '2026-12-01T12:05:00Z',
    updated_at: '2026-12-01T12:05:00Z',
    claim_id: id4,
    job_id: id5,
    title: 'TypeScript Grundlagen',
    lecturer_name: 'Dr. Anna Beispiel',
    time_zone: 'Europe/Berlin',
    minutes: 210,
    ...overrides,
  }
}

function makeRpcFixture(responseData: unknown, error: unknown = null, status = 200) {
  const session = { user: { id: id3 }, access_token: 'tok-timesheets' } as Session
  const abortSignal = vi.fn().mockResolvedValue({ data: responseData, error, status })
  const setHeader = vi.fn().mockReturnValue({ abortSignal })
  const rpc = vi.fn().mockReturnValue({ setHeader })
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const client = { auth: { getSession }, rpc } as unknown as SupabaseClient
  const ctx: RequestContext = {
    client,
    session,
    signal: new AbortController().signal,
    permissions: ['finance.manage'],
  }
  return { ctx, rpc, setHeader, abortSignal }
}

describe('timesheets library', () => {
  it('validates period bounds up to 93 days and computes current month default', () => {
    expect(isValidTimesheetPeriod('2026-12-01', '2027-01-01')).toBe(true)
    expect(isValidTimesheetPeriod('2026-01-01', '2026-04-04')).toBe(true)
    expect(isValidTimesheetPeriod('2026-01-01', '2026-04-05')).toBe(false)
    expect(isValidTimesheetPeriod('2026-12-01', '2026-12-01')).toBe(false)
    expect(isValidTimesheetPeriod('2026-12-05', '2026-12-01')).toBe(false)
    expect(defaultTimesheetPeriod(new Date('2026-02-15T10:00:00Z'))).toEqual({
      from: '2026-02-01',
      until: '2026-03-01',
    })
  })

  it('validates save payload intervals, break minutes, and NUL byte rejection', () => {
    const valid = {
      session_id: id2,
      starts_at: '2026-12-01T08:00:00Z',
      ends_at: '2026-12-01T10:00:00Z',
      break_minutes: 15,
      note: 'Alles erledigt',
    }
    expect(timesheetSavePayloadSchema.safeParse(valid).success).toBe(true)
    expect(timesheetSavePayloadSchema.safeParse({ ...valid, break_minutes: 120 }).success).toBe(false)
    expect(timesheetSavePayloadSchema.safeParse({ ...valid, ends_at: '2026-12-01T07:00:00Z' }).success).toBe(
      false,
    )
    expect(timesheetSavePayloadSchema.safeParse({ ...valid, ends_at: '2026-12-03T09:00:00Z' }).success).toBe(
      false,
    )
    expect(timesheetSavePayloadSchema.safeParse({ ...valid, note: 'bad\0text' }).success).toBe(false)
  })

  it('fetches timesheets via scopedRpc with p_from, p_until, and p_all', async () => {
    const item = makeTimesheet()
    const payload = {
      time_zone: 'Europe/Berlin',
      can_review: true,
      items: [item],
      sessions: [
        {
          id: id2,
          claim_id: id4,
          job_id: id5,
          title: 'TypeScript Grundlagen',
          starts_at: '2026-12-01T08:00:00Z',
          ends_at: '2026-12-01T12:00:00Z',
          time_zone: 'Europe/Berlin',
          editable: true,
        },
      ],
    }
    const { ctx, rpc, setHeader } = makeRpcFixture(payload)
    const result = await fetchTimesheets(ctx, { from: '2026-12-01', until: '2027-01-01', all: true })
    expect(result).toEqual(payload)
    expect(rpc).toHaveBeenCalledWith('timesheets', {
      p_from: '2026-12-01',
      p_until: '2027-01-01',
      p_all: true,
    })
    expect(setHeader).toHaveBeenCalledWith('Authorization', 'Bearer tok-timesheets')
  })

  it('saves timesheet with lowercased ids and expected version', async () => {
    const saved = makeTimesheet()
    const { ctx, rpc } = makeRpcFixture(saved)
    const result = await saveTimesheet(ctx, {
      id: id1.toUpperCase(),
      expectedVersion: 0,
      payload: {
        session_id: id2.toUpperCase(),
        starts_at: '2026-12-01T08:00:00Z',
        ends_at: '2026-12-01T12:00:00Z',
        break_minutes: 30,
        note: 'Unterricht Block 1',
      },
    })
    expect(result).toEqual(saved)
    expect(rpc).toHaveBeenCalledWith('save_timesheet', {
      p_id: id1,
      p_expected_version: 0,
      p_payload: {
        session_id: id2,
        starts_at: '2026-12-01T08:00:00Z',
        ends_at: '2026-12-01T12:00:00Z',
        break_minutes: 30,
        note: 'Unterricht Block 1',
      },
    })
  })

  it('enforces rejection reason length and sends idempotent request ids on manageTimesheet', async () => {
    const approved = makeTimesheet({ state: 'approved', version: 2 })
    const { ctx, rpc } = makeRpcFixture(approved)

    await expect(
      manageTimesheet(ctx, {
        id: id1,
        action: 'reject',
        requestId: id5,
        expectedVersion: 1,
        reason: 'kurz',
      }),
    ).rejects.toThrow()

    await expect(
      manageTimesheet(ctx, {
        id: id1,
        action: 'request_correction',
        requestId: id5,
        expectedVersion: 2,
        reason: '   ',
      }),
    ).rejects.toThrow()

    await expect(
      manageTimesheet(ctx, {
        id: id1,
        action: 'approve',
        requestId: id5.toUpperCase(),
        expectedVersion: 1,
      }),
    ).resolves.toEqual(approved)
    expect(rpc).toHaveBeenCalledWith('manage_timesheet', {
      p_id: id1,
      p_action: 'approve',
      p_request_id: id5,
      p_expected_version: 1,
      p_reason: '',
    })
  })

  it('parses timesheet history entries including null actor and before_state', async () => {
    const entries = [
      {
        id: id4,
        timesheet_id: id1,
        actor_id: null,
        action: 'saved',
        before_state: null,
        after_state: { state: 'draft' },
        created_at: '2026-12-01T12:05:00Z',
      },
    ]
    const { ctx, rpc } = makeRpcFixture(entries)
    await expect(fetchTimesheetHistory(ctx, id1)).resolves.toEqual(entries)
    expect(rpc).toHaveBeenCalledWith('timesheet_history', { p_id: id1 })
  })

  it('formats minutes, converts timezone inputs, builds CSV rows, and maps errors', () => {
    expect(formatTimesheetMinutes(210)).toBe('3 Std. 30 Min.')
    expect(formatTimesheetMinutes(65)).toBe('1 Std. 05 Min.')
    expect(formatTimesheetMinutes(-1)).toBe('–')

    const local = toLocalDatetimeInput('2026-12-01T08:00:00Z', 'Europe/Berlin')
    expect(local).toBe('2026-12-01T09:00')
    expect(fromLocalDatetimeInput(local, 'Europe/Berlin')).toBe('2026-12-01T08:00:00.000Z')
    expect(fromLocalDatetimeInput('', 'Europe/Berlin')).toBeNull()

    const rows = timesheetCsvRows([makeTimesheet()])
    expect(rows).toHaveLength(1)
    expect(rows[0]?.[0]).toBe(id1)
    expect(rows[0]?.[6]).toBe(210)
    expect(rows[0]?.[7]).toBe('Entwurf')

    expect(timesheetError({ status: 403 })).toBe('denied')
    expect(timesheetError({ status: 409 })).toBe('conflict')
    expect(timesheetError({ status: 400 })).toBe('invalid')
    expect(timesheetError(new Error('network_down'))).toBe('unavailable')
  })
})
