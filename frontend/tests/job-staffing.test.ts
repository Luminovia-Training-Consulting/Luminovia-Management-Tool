import { describe, it, expect, vi } from 'vitest'
import {
  assignmentCommand,
  assignmentRights,
  changeStaffing,
  inspectStaffing,
  candidates,
  assign,
  relatedLinks,
  type Staffing,
} from '../app/lib/job-staffing'
import { updatePreferences, saveRequirements } from '../app/lib/job-matching'
import { retries } from '../app/lib/job-management'
import { readAppeals, reviewAppeal } from '../app/lib/job-appeals'
import { notificationAction } from '../app/lib/notification-actions'
import { appendNotifications } from '../app/lib/notifications'
const id = crypto.randomUUID(),
  actor = crypto.randomUUID(),
  claim = crypto.randomUUID(),
  lecturer = crypto.randomUUID()
const now = new Date().toISOString()
const job = { id, status: 'published' } as const
const info = {
  version: 3,
  can_manage: true,
  can_edit: false,
  can_duplicate: false,
  claims: [],
  confirmed_count: 0,
}
const person = { id: lecturer, name: 'Mia', terms_version: 6, quote: null, eligibility: 'eligible' }
const state: Staffing = { job, actor, info, options: undefined }
const review = { chosen: lecturer, people: [person], reason: '', exception: false }
const booking = {
  id: claim,
  lecturer_id: lecturer,
  lecturer_name: 'Mia',
  status: 'confirmed',
  can_cancel: true,
  created_at: now,
} as const
const occupied = { ...state, info: { ...info, claims: [booking], replaceable_claim_ids: [claim] } }
describe('staffing', () => {
  it('routes exact versioned assignments and exceptions only when explicitly accepted', async () => {
    const request = vi
      .fn()
      .mockResolvedValueOnce(info)
      .mockResolvedValueOnce([person])
      .mockResolvedValueOnce({ status: 'confirmed', claim_id: claim })
    const loaded = await inspectStaffing(request, job, actor)
    const people = await candidates(request, loaded, 'Mia')
    const key = retries()
    const command = assignmentCommand(loaded, { ...review, people }, key)
    expect(command).toEqual({
      method: 'manual_assign_job',
      args: {
        p_lecturer_id: lecturer,
        p_expected_job_version: 3,
        p_terms_version: 6,
        p_request_id: expect.any(String),
        p_job_id: id,
      },
    })
    expect(assignmentCommand(loaded, review, key)).toEqual(command)
    expect(await assign(request, command)).toBe('confirmed')
    const restricted = { ...review, people: [{ ...person, eligibility: 'exception_available' }] }
    expect(() => assignmentCommand(state, restricted, key)).toThrow()
    expect(assignmentCommand(state, { ...restricted, exception: true }, key).method).toBe(
      'manual_assign_job_with_exception',
    )
  })
  it('enforces dispatch-only, ownership, active claim and approved replacement constraints', async () => {
    const request = vi.fn()
    expect(assignmentRights(info, { ...job, dispatch_only: true }, actor).assign).toBe(false)
    expect(() => assignmentCommand(occupied, review, retries())).toThrow()
    expect(() =>
      assignmentCommand(occupied, { ...review, replace: id, reason: 'Wechsel' }, retries()),
    ).toThrow()
    expect(
      assignmentCommand(
        occupied,
        { ...review, people: [{ ...person, id: actor }], chosen: actor, replace: claim, reason: 'Wechsel' },
        retries(),
      ).method,
    ).toBe('replace_job_lecturer')
    await expect(
      changeStaffing(
        request,
        { ...occupied, actor: lecturer },
        { action: 'cancel', claim, why: 'Nicht da' },
        retries(),
      ),
    ).rejects.toThrow()
    await expect(changeStaffing(request, occupied, { action: 'duplicate' }, retries())).rejects.toThrow()
    expect(request).not.toHaveBeenCalled()
    request.mockResolvedValueOnce(claim)
    await expect(
      changeStaffing(request, occupied, { action: 'cancel', claim, why: 'Nicht da' }, retries()),
    ).resolves.toBe(id)

    const reopenable: Staffing = {
      job: { id, status: 'archived' },
      actor,
      options: undefined,
      info: {
        ...info,
        claims: [{ ...booking, status: 'cancelled' }],
      },
    }
    const reopenRequest = vi.fn().mockResolvedValueOnce(id)
    await expect(
      changeStaffing(reopenRequest, reopenable, { action: 'reopen', why: 'abc' }, retries()),
    ).rejects.toThrow()
    expect(reopenRequest).not.toHaveBeenCalled()
    await expect(
      changeStaffing(reopenRequest, reopenable, { action: 'reopen', why: '  Neuer Bedarf  ' }, retries()),
    ).resolves.toBe(id)
    expect(reopenRequest).toHaveBeenCalledWith('manage_job_offer', {
      p_job_id: id,
      p_expected_version: 3,
      p_action: 'reopen',
      p_payload: { reason: 'Neuer Bedarf' },
      p_request_id: expect.any(String),
    })

    const deadline = '2027-01-15T10:00:00Z'
    reopenRequest.mockResolvedValueOnce(id).mockResolvedValueOnce(id)
    await expect(
      changeStaffing(
        reopenRequest,
        reopenable,
        { action: 'reopen', why: 'Neue Frist gesetzt', claimDeadline: deadline },
        retries(),
      ),
    ).resolves.toBe(id)
    expect(reopenRequest).toHaveBeenLastCalledWith('manage_job_offer', {
      p_job_id: id,
      p_expected_version: 3,
      p_action: 'reopen',
      p_payload: { reason: 'Neue Frist gesetzt', claim_deadline: deadline },
      p_request_id: expect.any(String),
    })

    await expect(
      changeStaffing(
        reopenRequest,
        reopenable,
        { action: 'reopen', why: 'Frist entfernen', claimDeadline: null },
        retries(),
      ),
    ).resolves.toBe(id)
    expect(reopenRequest).toHaveBeenLastCalledWith('manage_job_offer', {
      p_job_id: id,
      p_expected_version: 3,
      p_action: 'reopen',
      p_payload: { reason: 'Frist entfernen', claim_deadline: null },
      p_request_id: expect.any(String),
    })
  })
  it('allows manager cancellation of started confirmed claims and blocks without sending p_reason', async () => {
    const { blockLecturerForCompany } = await import('../app/lib/company-roster')
    const orgId = crypto.randomUUID()
    const started = {
      ...booking,
      created_at: '2020-01-01T08:00:00Z',
      can_cancel: true,
    }
    const startedState: Staffing = {
      ...state,
      info: { ...info, organisation_id: orgId, claims: [started] },
    }
    expect(assignmentRights(startedState.info, job, actor).cancel(started)).toBe(true)

    const request = vi
      .fn()
      .mockResolvedValueOnce(claim)
      .mockResolvedValueOnce({
        organisation_id: orgId,
        can_write: true,
        more: false,
        rows: [{ lecturer_id: lecturer, display_name: 'Mia', blocked: false, version: 2 }],
      })
      .mockResolvedValueOnce({
        lecturer_id: lecturer,
        display_name: 'Mia',
        blocked: true,
        version: 3,
      })

    await expect(
      changeStaffing(
        request,
        startedState,
        { action: 'cancel', claim, why: 'Nicht mehr im Kurs' },
        retries(),
      ),
    ).resolves.toBe(id)
    await expect(blockLecturerForCompany(request, orgId, lecturer, 'Mia')).resolves.toBe('blocked')
    expect(request).toHaveBeenLastCalledWith('set_company_lecturer_block', {
      p_organisation_id: orgId,
      p_lecturer_id: lecturer,
      p_blocked: true,
      p_expected_version: 2,
    })

    const already = vi.fn().mockResolvedValueOnce({
      organisation_id: orgId,
      can_write: true,
      more: false,
      rows: [{ lecturer_id: lecturer, display_name: 'Mia', blocked: true, version: 3 }],
    })
    await expect(blockLecturerForCompany(already, orgId, lecturer, 'Mia')).resolves.toBe('already_blocked')

    const readOnly = vi.fn().mockResolvedValueOnce({
      organisation_id: orgId,
      can_write: false,
      more: false,
      rows: [],
    })
    await expect(blockLecturerForCompany(readOnly, orgId, lecturer, 'Mia')).resolves.toBe('unavailable')
  })
  it('keeps the course link but hides participant chats without LMS access', async () => {
    const request = vi.fn().mockResolvedValue({
      course_id: id,
      rooms: [
        { id: claim, kind: 'participant_course' },
        { id: actor, kind: 'lecturer_course' },
      ],
    })
    expect(await relatedLinks(request, id, false)).toEqual({
      course: id,
      rooms: [{ id: actor, kind: 'lecturer_course' }],
    })
  })
  it('normalizes languages, binds original version and validates matching prerequisites', async () => {
    const prefs = {
      version: 4,
      delivery_formats: [],
      teaching_languages: [],
      teaching_days: [],
      teaching_start: null,
      teaching_end: null,
      urgent_cover: false,
    }
    const request = vi.fn().mockResolvedValue({ ...prefs, version: 5 })
    await expect(
      updatePreferences(request, prefs, { ...prefs, teaching_start: '08:00' }, 'en'),
    ).rejects.toThrow()
    const requirements = {
      version: 2,
      can_edit: true,
      qualification_topics: [],
      teaching_languages: [],
      document_evidence_required: true,
    }
    await expect(saveRequirements(request, id, requirements, requirements, 'de')).rejects.toThrow()
    expect(request).not.toHaveBeenCalled()
    await updatePreferences(request, prefs, prefs, 'DE, en DE')
    expect(request).toHaveBeenLastCalledWith('save_lecturer_matching_preferences', {
      p_expected_version: 4,
      p_payload: expect.objectContaining({ teaching_languages: ['de', 'en'] }),
    })
  })
})
describe('Appeals', () => {
  it('sends only server supplied claim IDs for active appeals on internal editions', async () => {
    const page = appendNotifications(
      {
        as_of: now,
        unread_count: 1,
        items: [
          {
            id,
            read_at: null,
            created_at: now,
            title: 'Absage',
            appeal_status: 'available',
            appeal_claim_id: claim,
            href: '/jobs',
          },
        ],
      },
      false,
    )
    const request = vi.fn().mockResolvedValue(1)
    const appeal = { action: 'appeal' as const, id, reason: 'Rückfrage' }
    await expect(notificationAction(request, page, false, appeal)).rejects.toThrow()
    await expect(notificationAction(request, page, true, { ...appeal, id: actor })).rejects.toThrow()
    expect(request).not.toHaveBeenCalled()
    await notificationAction(request, page, true, appeal)
    expect(request).toHaveBeenLastCalledWith('submit_assignment_removal_appeal', {
      p_claim_id: claim,
      p_reason: 'Rückfrage',
    })
    await notificationAction(request, page, true, { action: 'read-all' })
    expect(request).toHaveBeenLastCalledWith('mark_notifications', {
      p_ids: null,
      p_all_before: now,
      p_read: true,
    })
  })
  it('rejects repeated pages and terminal decisions', async () => {
    const row = {
      job_id: id,
      claim_id: claim,
      title: 'Kurs',
      display_name: 'Mia',
      removal_reason: null,
      reason: 'Rückfrage',
      created_at: now,
      decision: true,
      decision_reason: 'Nachbesetzt',
    }
    const request = vi.fn().mockResolvedValue([row])
    const page = await readAppeals(request, false)
    await expect(reviewAppeal(request, page, claim, false, 'Erneut')).rejects.toThrow()
    await expect(readAppeals(request, false, { ...page, more: true })).rejects.toThrow()
  })
})
