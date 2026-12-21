import { describe, it, expect, vi } from 'vitest'
import {
  applyPublication,
  preparePublication,
  publication,
  readBriefing,
  readBriefingRecord,
  displayedContact,
  saveBriefing,
  retries,
  briefingValues,
  saveView,
  removeView,
  type Publication,
} from '../app/lib/job-management'
import { discoveryFilters, defaultJobFilters } from '../app/lib/jobs'
import { teachingDays, reportIllness } from '../app/lib/job-sick-day'
import type { Allocation } from '../app/lib/orders'
const id = crypto.randomUUID(),
  person = { id: crypto.randomUUID(), name: 'Anna' }
const job = { id, status: 'published' } as const
const item = {
  reference_url: '',
  reference_label: '',
  reference_description: '',
  contact_name: '',
  contact_phone: '',
  contact_email: '',
  contact_description: '',
  contact_visibility: 'after_claim',
  can_manage: true,
  can_edit: true,
  version: 3,
  has_contact: true,
  contact_visible: false,
  fallback_contact: { name: 'Hidden', email: 'private@example.invalid', phone: '' },
}
const plan: Publication = {
  version: 3,
  time_zone: 'Europe/Berlin',
  state: null,
  can_schedule: true,
  opens_at: null,
  selection_ends_at: null,
  audience: null,
  invitees: [],
}
describe('job controls', () => {
  it('redacts withheld contacts and never reads a dispatch-only briefing', async () => {
    const request = vi.fn()
    await expect(readBriefing(request, { ...job, dispatch_only: true })).rejects.toThrow()
    expect(request).not.toHaveBeenCalled()
    expect(displayedContact(readBriefingRecord(item))).toBeNull()
    expect(() => readBriefingRecord({ ...item, contact_name: 'Hidden' })).toThrow()
    expect(displayedContact(readBriefingRecord({ ...item, has_contact: false }))).toMatchObject({
      name: 'Hidden',
    })
  })
  it('sends only reviewed briefing fields with a canonical URL, pinned version and retry ID', async () => {
    const current = readBriefingRecord(item),
      draft = briefingValues(current)
    const request = vi.fn().mockResolvedValue({ ...item, version: 4 })
    const key = retries()
    await expect(
      saveBriefing(
        request,
        job,
        current,
        { ...draft, reference_url: 'https://example.invalid@other.invalid' },
        key,
      ),
    ).rejects.toThrow()
    await expect(saveBriefing(request, { ...job, status: 'archived' }, current, draft, key)).rejects.toThrow()
    expect(request).not.toHaveBeenCalled()
    const data = { ...draft, reference_url: 'https://beispiel.de' }
    await saveBriefing(request, job, current, data, key)
    await saveBriefing(request, job, current, data, key)
    expect(request.mock.calls[0]).toEqual(request.mock.calls[1])
    expect(request).toHaveBeenCalledWith('save_job_briefing', {
      p_job_id: id,
      p_expected_version: 3,
      p_request_id: expect.any(String),
      p_payload: { ...draft, reference_url: 'https://beispiel.de/' },
    })
  })
  it('guards publication, refuses skipped local times, duplicates, empty private audiences and plan races', async () => {
    const request = vi
      .fn()
      .mockResolvedValueOnce({ can_manage: false })
      .mockResolvedValueOnce({ ...plan, version: 4 })
    await expect(publication(request, id)).rejects.toThrow()
    expect(() =>
      preparePublication(plan, 'priority', '2035-03-25T02:30', '2035-04-04T10:00', [person]),
    ).toThrow()
    expect(() => preparePublication(plan, 'selected', '', '2035-04-04T10:00', [])).toThrow()
    expect(() => preparePublication(plan, 'selected', '', '2035-04-04T10:00', [person, person])).toThrow()
    const action = preparePublication(plan, 'priority', '2035-04-04T10:00', '2035-04-05T10:00', [person])
    await expect(
      applyPublication(request, id, { ...plan, state: 'active' }, action, retries()),
    ).rejects.toThrow()
    await applyPublication(request, id, plan, action, retries())
    expect(request).toHaveBeenCalledTimes(2)
    expect(request).toHaveBeenLastCalledWith('job_publication_action', {
      p_job_id: id,
      p_action: 'schedule',
      p_request_id: expect.any(String),
      p_expected_version: 3,
      p_payload: expect.objectContaining({ lecturer_ids: [person.id], audience: 'priority' }),
    })
  })
  it('keeps bounded, versioned saved views and validates amount units', async () => {
    expect(() =>
      discoveryFilters('', false, { ...defaultJobFilters, min_rate: 20, currency: 'EUR' }),
    ).toThrow()
    const filters = discoveryFilters('Linux', true, {
      ...defaultJobFilters,
      min_rate: 20,
      currency: 'EUR',
      unit: 'per_hour',
      topic_ids: [person.id],
    })
    const request = vi
      .fn()
      .mockResolvedValue({
        id,
        name: 'Linux',
        created_at: new Date().toISOString(),
        updated_at: new Date().toISOString(),
        version: 1,
        filters,
      })
    const view = await saveView(request, undefined, 'Linux', filters, () => id)
    await removeView(request, view)
    expect(request).toHaveBeenLastCalledWith('remove_job_view', { p_id: id, p_expected_version: 1 })
    expect(view.filters).toEqual(filters)
  })
  it('groups future sessions by local date and releases only one confirmed day per request', async () => {
    const slot = {
      id,
      claim_id: person.id,
      released_at: null,
      starts_at: '2035-01-02T23:10:00Z',
      ends_at: '2035-01-02T23:50:00Z',
    }
    const assignment: Allocation = {
      id: person.id,
      lecturer_id: crypto.randomUUID(),
      status: 'confirmed',
      job_id: crypto.randomUUID(),
      created_at: new Date().toISOString(),
      terms_version: 1,
      assignment_sessions: [
        slot,
        {
          ...slot,
          id: crypto.randomUUID(),
          starts_at: '2035-01-03T08:00:00Z',
          ends_at: '2035-01-03T12:00:00Z',
        },
      ],
    }
    expect(teachingDays(assignment, 'Europe/Berlin')).toHaveLength(1)
    const request = vi
      .fn()
      .mockResolvedValue({ job_id: crypto.randomUUID(), teaching_date: '2035-01-03', released_sessions: 2 })
    await expect(
      reportIllness(request, assignment, 'Europe/Berlin', '2035-01-02', retries()),
    ).rejects.toThrow()
    await reportIllness(request, assignment, 'Europe/Berlin', '2035-01-03', retries())
    expect(request).toHaveBeenCalledTimes(1)
    expect(request).toHaveBeenCalledWith('report_assignment_sick_day', {
      p_claim_id: person.id,
      p_session_id: id,
      p_request_id: expect.any(String),
    })
  })
})
