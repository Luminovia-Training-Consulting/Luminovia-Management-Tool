import { describe, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  readCompanies,
  readCompanyContacts,
  readCompanyEmployees,
  readCompanyParticipants,
  type Company,
  type CompanyContext,
} from '../app/lib/company-directory'
import { dispatch, updateDispatch } from '../app/lib/company-dispatch'
import { changeRoster, readRoster, restrictions, setRestriction } from '../app/lib/company-roster'
import type { ScopedRpc } from '../app/lib/scoped-rpc'

const companyId = 'c1000000-0000-4000-8000-000000000001'
const lecturerId = 'c2000000-0000-4000-8000-000000000001'
const participantId = 'c3000000-0000-4000-8000-000000000001'
const contactId = 'c4000000-0000-4000-8000-000000000001'
const classId = 'c5000000-0000-4000-8000-000000000001'
const actorId = 'c6000000-0000-4000-8000-000000000001'

const company: Company = {
  id: companyId,
  name: 'Nordlicht GmbH',
  country: 'DE',
  city: 'Hamburg',
  industry: null,
  time_zone: 'Europe/Berlin',
  tags: [],
  archived_at: null,
}

function makeFixture(companySelfService: boolean) {
  const session = { user: { id: actorId }, access_token: 'client-token' } as Session
  const responses: Record<string, { data: unknown; error?: unknown }> = {}
  const rpc = vi.fn((route: string) => ({
    setHeader: () => ({
      abortSignal: async () => responses[route] ?? { data: null },
    }),
  }))
  const client = {
    rpc,
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
  } as unknown as SupabaseClient
  const ctx: CompanyContext = {
    client,
    session,
    permissions: [],
    signal: new AbortController().signal,
    ...(companySelfService ? { companySelfService: true } : {}),
  }
  return { ctx, rpc, responses }
}

describe('company self-service authorization boundaries', () => {
  it('denies roster, dispatch, and participant reads without companySelfService or admin permissions', async () => {
    const { ctx, rpc } = makeFixture(false)
    await expect(readRoster(ctx, company)).rejects.toThrow('denied')
    await expect(restrictions(ctx, company, '')).rejects.toThrow('denied')
    await expect(dispatch(ctx, company)).rejects.toThrow('denied')
    await expect(readCompanyParticipants(ctx, company)).rejects.toThrow('denied')
    expect(rpc).not.toHaveBeenCalled()
  })

  it('keeps staff-only directory, contacts, and employee endpoints denied even with companySelfService', async () => {
    const { ctx, rpc } = makeFixture(true)
    await expect(readCompanies(ctx)).rejects.toThrow('denied')
    await expect(readCompanyContacts(ctx, companyId)).rejects.toThrow('denied')
    await expect(readCompanyEmployees(ctx, companyId, [])).rejects.toThrow('denied')
    expect(rpc).not.toHaveBeenCalled()
  })

  it('allows verified company self-service roster read, remove-only mutation, and blocks', async () => {
    const { ctx, rpc, responses } = makeFixture(true)
    responses.company_lecturer_roster = {
      data: {
        can_add: false,
        members: [{ id: lecturerId, display_name: 'Dr. Clara Muster' }],
        candidates: [{ id: participantId, display_name: 'Hidden Candidate' }],
      },
    }
    const roster = await readRoster(ctx, company)
    expect(roster.can_add).toBe(false)
    expect(roster.candidates).toEqual([])
    expect(roster.members).toHaveLength(1)

    await expect(changeRoster(ctx, company, roster, participantId, false)).rejects.toThrow('denied')

    responses.set_company_lecturer = { data: null }
    await changeRoster(ctx, company, roster, lecturerId, true)
    expect(rpc).toHaveBeenLastCalledWith('set_company_lecturer', {
      p_organisation_id: companyId,
      p_lecturer_id: lecturerId,
      p_remove: true,
    })

    const blockRow = {
      lecturer_id: lecturerId,
      display_name: 'Dr. Clara Muster',
      blocked: false,
      version: 0,
    }
    responses.company_lecturer_blocks = {
      data: { organisation_id: companyId, can_write: true, rows: [blockRow], more: false },
    }
    const blockList = await restrictions(ctx, company, '')
    expect(blockList.rows).toEqual([blockRow])

    responses.set_company_lecturer_block = { data: { ...blockRow, blocked: true, version: 1 } }
    await setRestriction(ctx, company, blockList, blockList.rows[0]!)
    expect(rpc).toHaveBeenLastCalledWith('set_company_lecturer_block', {
      p_organisation_id: companyId,
      p_lecturer_id: lecturerId,
      p_blocked: true,
      p_expected_version: 0,
    })
  })

  it('allows verified company self-service dispatch and participants reads/updates', async () => {
    const { ctx, rpc, responses } = makeFixture(true)
    const dir = {
      classes: [{ id: classId, name: 'Team A', meeting_url: 'https://meet.example.invalid/a' }],
      contacts: [{ id: contactId, name: 'Erika Muster', email: 'erika@example.invalid', phone: '' }],
      contact_id: contactId,
      contact_source: 'company_default' as const,
    }
    responses.company_class_directory = { data: dir }
    const loaded = await dispatch(ctx, company)
    expect(loaded.classes).toHaveLength(1)

    responses.save_company_dispatch_class = { data: dir }
    await updateDispatch(
      ctx,
      company,
      loaded,
      {
        kind: 'class',
        draft: { id: classId, name: 'Team A', meeting_url: 'https://meet.example.invalid/a' },
      },
      true,
    )
    expect(rpc).toHaveBeenLastCalledWith('save_company_dispatch_class', {
      p_organisation_id: companyId,
      p_class_id: classId,
      p_name: 'Team A',
      p_meeting_url: 'https://meet.example.invalid/a',
    })

    responses.company_participant_access = { data: { organisation_id: companyId, standard_enabled: true } }
    responses.company_participants = {
      data: [
        {
          user_id: participantId,
          display_name: 'Kim Lernend',
          luminovia_user_id: 'L-100',
          joined_at: '2026-01-10T10:00:00Z',
          company_reference: 'REF-1',
          class_name: 'Team A',
        },
      ],
    }
    const people = await readCompanyParticipants(ctx, company)
    expect(people).toHaveLength(1)
    expect(people[0]!.display_name).toBe('Kim Lernend')
  })
})

describe('company participant management, invitations, and lecturer decisions', () => {
  const jobId = 'c7000000-0000-4000-8000-000000000001'
  const claimId = 'c8000000-0000-4000-8000-000000000001'
  const runId = 'c9000000-0000-4000-8000-000000000001'
  const reqId = 'ca000000-0000-4000-8000-000000000001'

  it('calls exact participant management RPC signatures and denies unauthenticated context', async () => {
    const participantsMod = await import('../app/lib/company-participants')
    const denied = makeFixture(false)
    await expect(participantsMod.readManagedParticipants(denied.ctx, company)).rejects.toThrow('denied')
    expect(denied.rpc).not.toHaveBeenCalled()

    const { ctx, rpc, responses } = makeFixture(true)
    responses.company_participant_access = {
      data: { organisation_id: companyId, standard_enabled: true, premium_enabled: false },
    }
    responses.company_participants = {
      data: [
        {
          user_id: participantId,
          luminovia_user_id: 'L-100',
          display_name: 'Kim Lernend',
          joined_at: '2026-01-10T10:00:00Z',
          version: 2,
          company_reference: 'REF-1',
          class_id: classId,
          class_name: 'Team A',
        },
      ],
    }
    const list = await participantsMod.readManagedParticipants(ctx, company)
    expect(list[0]!.version).toBe(2)

    responses.request_company_participant_link = { data: { status: 'request_submitted' } }
    await participantsMod.requestParticipantLink(ctx, company, '  lum-42 ', reqId)
    expect(rpc).toHaveBeenLastCalledWith('request_company_participant_link', {
      p_organisation_id: companyId,
      p_luminovia_user_id: 'LUM-42',
      p_request_id: reqId,
    })

    responses.set_company_participant_class = { data: null }
    await participantsMod.setParticipantClass(ctx, company, list[0]!, classId)
    expect(rpc).toHaveBeenLastCalledWith('set_company_participant_class', {
      p_organisation_id: companyId,
      p_user_id: participantId,
      p_expected_version: 2,
      p_class_id: classId,
    })

    responses.set_company_participant_reference = { data: { company_reference: null, version: 3 } }
    await participantsMod.setParticipantReference(ctx, company, list[0]!, '')
    expect(rpc).toHaveBeenLastCalledWith('set_company_participant_reference', {
      p_organisation_id: companyId,
      p_user_id: participantId,
      p_expected_version: 2,
      p_reference: null,
    })

    responses.company_participant_assignable_courses = {
      data: {
        items: [
          {
            run_id: runId,
            title: 'TypeScript',
            time_zone: 'Europe/Berlin',
            starts_at: '2026-06-01T08:00:00Z',
            ends_at: '2026-06-01T16:00:00Z',
          },
        ],
        has_more: false,
      },
    }
    const courses = await participantsMod.readAssignableCourses(ctx, company, participantId, 'Type')
    expect(courses.items[0]!.run_id).toBe(runId)
    expect(rpc).toHaveBeenLastCalledWith('company_participant_assignable_courses', {
      p_organisation_id: companyId,
      p_user_id: participantId,
      p_search: 'Type',
      p_limit: 30,
      p_offset: 0,
    })

    responses.assign_company_participant_courses = { data: { enrolled: [runId], unchanged: [] } }
    await participantsMod.assignParticipantCourses(ctx, company, participantId, [runId, runId])
    expect(rpc).toHaveBeenLastCalledWith('assign_company_participant_courses', {
      p_organisation_id: companyId,
      p_user_id: participantId,
      p_run_ids: [runId],
    })

    responses.remove_company_participant = {
      data: { status: 'removed', organisation_id: companyId, user_id: participantId, version: 4 },
    }
    await participantsMod.removeParticipant(ctx, company, list[0]!, reqId)
    expect(rpc).toHaveBeenLastCalledWith('remove_company_participant', {
      p_organisation_id: companyId,
      p_user_id: participantId,
      p_request_id: reqId,
      p_expected_version: 2,
    })
  })

  it('calls exact participant invitation and company lecturer decision RPC signatures', async () => {
    const inviteMod = await import('../app/lib/participant-invitations')
    const decisionMod = await import('../app/lib/company-lecturer-decisions')
    const scoped = vi.fn(async (route: string) => {
      switch (route) {
        case 'my_company_participant_invitations':
          return [
            {
              organisation_id: companyId,
              organisation_name: 'Nordlicht GmbH',
              version: 1,
              source: 'luminovia_user_id',
              expires_at: '2027-01-10T10:00:00Z',
            },
          ]
        case 'accept_company_participant_invitation':
          return { status: 'accepted', organisation_id: companyId, version: 2 }
        default:
          return null
      }
    })
    const inv = await inviteMod.readMyParticipantInvitations(scoped as unknown as ScopedRpc)
    expect(inv).toHaveLength(1)
    await inviteMod.acceptParticipantInvitation(scoped as unknown as ScopedRpc, inv[0]!, reqId)
    expect(scoped).toHaveBeenLastCalledWith('accept_company_participant_invitation', {
      p_organisation_id: companyId,
      p_request_id: reqId,
      p_expected_version: 1,
    })

    const { ctx, rpc, responses } = makeFixture(true)
    responses.company_lecturer_decisions = {
      data: [
        {
          claim_id: claimId,
          lecturer_id: lecturerId,
          lecturer_name: 'Dr. Clara Muster',
          status: 'pending',
          deadline: '2026-06-01T10:00:00Z',
          can_reject: true,
        },
      ],
    }
    responses.company_rejected_lecturers = {
      data: [{ claim_id: claimId, lecturer_name: 'Dr. Clara Muster' }],
    }
    const decisions = await decisionMod.readCompanyLecturerDecisions(ctx, jobId)
    expect(decisions[0]!.claim_id).toBe(claimId)
    expect(rpc).toHaveBeenLastCalledWith('company_lecturer_decisions', { p_job_id: jobId })

    const rejected = await decisionMod.readCompanyRejectedLecturers(ctx, jobId)
    expect(rejected).toHaveLength(1)
    expect(rpc).toHaveBeenLastCalledWith('company_rejected_lecturers', { p_job: jobId })

    responses.decide_company_lecturer = { data: null }
    await decisionMod.decideCompanyLecturer(ctx, claimId, 'rejected')
    expect(rpc).toHaveBeenLastCalledWith('decide_company_lecturer', {
      p_claim_id: claimId,
      p_decision: 'rejected',
    })

    responses.release_company_rejection = { data: null }
    await decisionMod.releaseCompanyRejection(ctx, claimId)
    expect(rpc).toHaveBeenLastCalledWith('release_company_rejection', { p_claim: claimId })
  })

  it('supports removing accepted lecturers, parsing review_required, and blocking via versioned API', async () => {
    const decisionMod = await import('../app/lib/company-lecturer-decisions')
    const rosterMod = await import('../app/lib/company-roster')
    const { ctx, rpc, responses } = makeFixture(true)

    responses.company_lecturer_decisions = {
      data: [
        {
          claim_id: claimId,
          lecturer_id: lecturerId,
          lecturer_name: 'Dr. Clara Muster',
          status: 'accepted',
          deadline: '2020-01-01T10:00:00Z',
          can_reject: true,
        },
      ],
    }
    const accepted = await decisionMod.readCompanyLecturerDecisions(ctx, jobId)
    expect(accepted[0]!.status).toBe('accepted')
    expect(accepted[0]!.can_reject).toBe(true)

    responses.decide_company_lecturer = { data: null }
    await decisionMod.decideCompanyLecturer(ctx, claimId, 'rejected')
    expect(rpc).toHaveBeenLastCalledWith('decide_company_lecturer', {
      p_claim_id: claimId,
      p_decision: 'rejected',
    })

    responses.company_lecturer_decisions = {
      data: [
        {
          claim_id: claimId,
          lecturer_id: lecturerId,
          lecturer_name: 'Dr. Clara Muster',
          status: 'review_required',
          deadline: '2020-01-01T10:00:00Z',
          can_reject: true,
        },
      ],
    }
    const review = await decisionMod.readCompanyLecturerDecisions(ctx, jobId)
    expect(review[0]!.status).toBe('review_required')

    const blockRpc = vi
      .fn()
      .mockResolvedValueOnce({
        organisation_id: companyId,
        can_write: true,
        more: false,
        rows: [{ lecturer_id: lecturerId, display_name: 'Dr. Clara Muster', blocked: false, version: 0 }],
      })
      .mockResolvedValueOnce({
        lecturer_id: lecturerId,
        display_name: 'Dr. Clara Muster',
        blocked: true,
        version: 1,
      })
    await expect(
      rosterMod.blockLecturerForCompany(blockRpc, companyId, lecturerId, 'Dr. Clara Muster'),
    ).resolves.toBe('blocked')
    expect(blockRpc).toHaveBeenLastCalledWith('set_company_lecturer_block', {
      p_organisation_id: companyId,
      p_lecturer_id: lecturerId,
      p_blocked: true,
      p_expected_version: 0,
    })
  })
})
