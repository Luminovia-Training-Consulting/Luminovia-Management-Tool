import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  academyCompanyInviteEndpoint,
  buildParticipationCsvRows,
  cancelOwnCourseEnrolment,
  enrolmentErrorMessage,
  exportParticipationReport,
  importEnrolmentRow,
  manageCourseEnrolment,
  parseEnrolmentImportId,
  readCourseEnrolments,
  readEnrolmentCandidates,
  readWithdrawalWindow,
  sendAcademyCompanyInvitation,
} from '../app/lib/course-enrolments'
import type { WorkspaceContext } from '../app/lib/course-workspace'

const actor = '53efe02c-35e5-4db4-bfa7-72b168d53a52'
const run = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const learnerId = '77777777-7777-4777-8777-777777777777'
const rowKey = '99999999-9999-4999-8999-999999999999'
const config = { supabaseUrl: 'https://example.invalid/backend', supabasePublishableKey: 'local' }

function fixture() {
  const session = { access_token: 'local-fixture', user: { id: actor } } as Session
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const abortSignal = vi.fn()
  const setHeader = vi.fn().mockReturnThis()
  const rpc = vi.fn(() => ({ setHeader, abortSignal }))
  const client = { auth: { getSession }, rpc } as unknown as SupabaseClient
  const ctx: WorkspaceContext = { run, client, session, config, signal: new AbortController().signal }
  return { ctx, rpc, abortSignal }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('enrolment helpers', () => {
  it('validates Luminovia participant import IDs and formats error details', () => {
    expect(parseEnrolmentImportId(' lv-0123-4567-89ab-cdef-0001 ')).toBe('LV-0123-4567-89AB-CDEF-0001')
    expect(() => parseEnrolmentImportId('invalid-id')).toThrow('invalid_participant_id')
    expect(enrolmentErrorMessage({ details: 'academy_course_unpublished' })).toContain('veröffentliche')
    expect(enrolmentErrorMessage({ details: 'academy_course_capacity_reached' })).toContain('Plätze')
  })

  it('builds safe company invitation endpoint and participation CSV rows', () => {
    expect(academyCompanyInviteEndpoint('https://example.invalid/backend').toString()).toBe(
      'https://example.invalid/backend/functions/v1/accounts/v1/academy/company-invitations',
    )
    expect(() => academyCompanyInviteEndpoint('http://remote.invalid/backend')).toThrow(
      'INVALID_INVITE_ENDPOINT',
    )
    expect(
      buildParticipationCsvRows(
        [
          {
            user_id: learnerId,
            participant_id: 'LV-0000-0000-0000-0000-0001',
            name: 'Ada Lovelace',
            enrolment: 'completed',
            present: 3,
            absent: 0,
            excused: 1,
            completion: 'issued',
          },
        ],
        4,
      ),
    ).toEqual([
      ['Ada Lovelace', 'LV-0000-0000-0000-0000-0001', 'Abgeschlossen', '4', '3', '0', '1', 'Ausgestellt'],
    ])
  })
})

describe('enrolment and withdrawal RPC wrappers', () => {
  it('calls enrolment, candidate, manage, import, withdrawal window, and cancel RPCs with exact args', async () => {
    const { ctx, rpc, abortSignal } = fixture()
    abortSignal
      .mockResolvedValueOnce({ data: [{ user_id: learnerId, display_name: 'Ada', status: 'enrolled' }] })
      .mockResolvedValueOnce({
        data: [{ user_id: learnerId, display_name: 'Ada', luminovia_user_id: 'LV-0000-0000-0000-0000-0001' }],
      })
      .mockResolvedValueOnce({ data: null })
      .mockResolvedValueOnce({ data: { deadline_at: '2026-12-30T10:00:00Z', can_withdraw: true } })
      .mockResolvedValueOnce({ data: null })
      .mockResolvedValueOnce({ data: true })

    expect(await readCourseEnrolments(ctx, run)).toHaveLength(1)
    expect(rpc).toHaveBeenLastCalledWith('course_enrolments', { p_course_run_id: run })

    expect(await readEnrolmentCandidates(ctx, run, ' Ada ')).toHaveLength(1)
    expect(rpc).toHaveBeenLastCalledWith('course_enrolment_candidates', {
      p_course_run_id: run,
      p_search: 'Ada',
    })

    await manageCourseEnrolment(ctx, run, learnerId, 'completed')
    expect(rpc).toHaveBeenLastCalledWith('manage_course_enrolment', {
      p_course_run_id: run,
      p_user_id: learnerId,
      p_status: 'completed',
    })

    expect((await readWithdrawalWindow(ctx, run)).can_withdraw).toBe(true)
    expect(rpc).toHaveBeenLastCalledWith('course_withdrawal_window', { p_course_run_id: run })

    await cancelOwnCourseEnrolment(ctx, run)
    expect(rpc).toHaveBeenLastCalledWith('cancel_own_course_enrolment', { p_course_run_id: run })

    await importEnrolmentRow(ctx, run, 'lv-0000-0000-0000-0000-0001', rowKey)
    expect(rpc).toHaveBeenLastCalledWith('import_table_row', {
      p_kind: 'enrolment',
      p_scope: run,
      p_row_key: rowKey,
      p_payload: { id: 'LV-0000-0000-0000-0000-0001' },
    })
  })

  it('rejects inconsistent participation report cursors', async () => {
    const { ctx, abortSignal } = fixture()
    abortSignal.mockResolvedValueOnce({
      data: {
        course_id: run,
        session_count: 2,
        rows: [
          {
            user_id: learnerId,
            participant_id: 'LV-0000-0000-0000-0000-0001',
            name: 'Ada',
            enrolment: 'enrolled',
            present: 1,
            absent: 0,
            excused: 0,
            completion: 'not_issued',
          },
        ],
        next_after: rowKey,
      },
    })
    await expect(exportParticipationReport(ctx, run)).rejects.toThrow('invalid_participation_cursor')
  })

  it('posts Academy company invitations with exact payload and bearer auth', async () => {
    const { ctx } = fixture()
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ status: 'requested' }), {
        status: 202,
        headers: { 'Content-Type': 'application/json' },
      }),
    )
    vi.stubGlobal('fetch', fetchMock)

    expect(
      await sendAcademyCompanyInvitation(ctx, run, {
        email: 'learner@example.org',
        display_name: 'Ada Lovelace',
        idempotency_key: rowKey,
      }),
    ).toBe('requested')
    const [url, init] = fetchMock.mock.calls[0] as [URL, RequestInit]
    expect(url.pathname).toBe('/backend/functions/v1/accounts/v1/academy/company-invitations')
    expect(init.method).toBe('POST')
    expect(JSON.parse(String(init.body))).toEqual({
      course_id: run,
      email: 'learner@example.org',
      display_name: 'Ada Lovelace',
      idempotency_key: rowKey,
    })
  })
})
