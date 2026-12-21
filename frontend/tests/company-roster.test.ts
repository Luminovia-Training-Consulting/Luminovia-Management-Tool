import { describe, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { isBlockConflict, restrictions, setRestriction } from '../app/lib/company-roster'
import type { Company, CompanyContext } from '../app/lib/company-directory'

const companyId = 'b1000000-0000-4000-8000-000000000001'
const otherCompanyId = 'b1000000-0000-4000-8000-000000000002'
const lecturerBlockedId = 'b2000000-0000-4000-8000-000000000001'
const lecturerAllowedId = 'b2000000-0000-4000-8000-000000000002'
const actorId = 'b3000000-0000-4000-8000-000000000001'

const company: Company = {
  id: companyId,
  name: 'Beispiel GmbH',
  city: 'Berlin',
  country: 'DE',
  industry: null,
  time_zone: 'Europe/Berlin',
  tags: [],
  archived_at: null,
}

function fixture() {
  const session = { user: { id: actorId }, access_token: 'test-token' } as Session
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
    permissions: ['organisations.manage'],
    signal: new AbortController().signal,
  }
  return { ctx, rpc, responses }
}

describe('company roster lecturer blocks', () => {
  it('detects optimistic block conflicts across codes, messages, and HTTP 409 status', () => {
    expect(isBlockConflict({ code: 'PT409' })).toBe(true)
    expect(isBlockConflict({ code: '40001' })).toBe(true)
    expect(isBlockConflict({ message: 'revision_conflict' })).toBe(true)
    expect(isBlockConflict({ status: 409 })).toBe(true)
    expect(isBlockConflict({ context: { status: 409 } })).toBe(true)

    expect(isBlockConflict({ code: '42501', status: 403 })).toBe(false)
    expect(isBlockConflict({ code: '50000', message: 'other', context: { status: 500 } })).toBe(false)
    expect(isBlockConflict(new Error('denied'))).toBe(false)
    expect(isBlockConflict(null)).toBe(false)
    expect(isBlockConflict(undefined)).toBe(false)
  })

  it('loads restrictions scoped to the active company with trimmed search and rejects bad responses', async () => {
    const { ctx, rpc, responses } = fixture()
    const row = {
      lecturer_id: lecturerBlockedId,
      display_name: 'Sam Gesperrt',
      blocked: true,
      version: 2,
    }
    await expect(restrictions({ ...ctx, permissions: [] }, company, 'Sam')).rejects.toThrow('denied')
    await expect(restrictions(ctx, { ...company, archived_at: '2026-01-01T00:00:00Z' }, '')).rejects.toThrow(
      'denied',
    )
    expect(rpc).not.toHaveBeenCalled()

    responses.company_lecturer_blocks = {
      data: { organisation_id: companyId, can_write: true, rows: [row], more: false },
    }
    const result = await restrictions(ctx, company, '  Sam  ')
    expect(result.rows).toEqual([row])
    expect(rpc).toHaveBeenCalledWith('company_lecturer_blocks', {
      p_organisation_id: companyId,
      p_search: 'Sam',
    })

    responses.company_lecturer_blocks = {
      data: { organisation_id: otherCompanyId, can_write: true, rows: [row], more: false },
    }
    await expect(restrictions(ctx, company, '')).rejects.toThrow('changed')

    responses.company_lecturer_blocks = {
      data: { organisation_id: companyId, can_write: true, rows: [row, row], more: false },
    }
    await expect(restrictions(ctx, company, '')).rejects.toThrow('changed')
  })

  it('unblocks a company-set block and blocks another lecturer while enforcing version and scope checks', async () => {
    const { ctx, rpc, responses } = fixture()
    const companySetBlock = {
      lecturer_id: lecturerBlockedId,
      display_name: 'Sam Gesperrt',
      blocked: true,
      version: 3,
    }
    const allowedLecturer = {
      lecturer_id: lecturerAllowedId,
      display_name: 'Alex Frei',
      blocked: false,
      version: 0,
    }
    const snapshot = {
      organisation_id: companyId,
      can_write: true,
      rows: [companySetBlock, allowedLecturer],
      more: false,
    }

    await expect(
      setRestriction(ctx, company, { ...snapshot, can_write: false }, companySetBlock),
    ).rejects.toThrow('denied')
    await expect(
      setRestriction(ctx, company, { ...snapshot, organisation_id: otherCompanyId }, companySetBlock),
    ).rejects.toThrow('denied')
    await expect(setRestriction(ctx, company, snapshot, { ...companySetBlock })).rejects.toThrow('denied')
    expect(rpc).not.toHaveBeenCalled()

    responses.set_company_lecturer_block = {
      data: { ...companySetBlock, blocked: false, version: 4 },
    }
    await setRestriction(ctx, company, snapshot, companySetBlock)
    expect(rpc).toHaveBeenLastCalledWith('set_company_lecturer_block', {
      p_organisation_id: companyId,
      p_lecturer_id: lecturerBlockedId,
      p_blocked: false,
      p_expected_version: 3,
    })

    responses.set_company_lecturer_block = {
      data: { ...allowedLecturer, blocked: true, version: 1 },
    }
    await setRestriction(ctx, company, snapshot, allowedLecturer)
    expect(rpc).toHaveBeenLastCalledWith('set_company_lecturer_block', {
      p_organisation_id: companyId,
      p_lecturer_id: lecturerAllowedId,
      p_blocked: true,
      p_expected_version: 0,
    })

    responses.set_company_lecturer_block = {
      data: { ...allowedLecturer, blocked: true, version: 3 },
    }
    await expect(setRestriction(ctx, company, snapshot, allowedLecturer)).rejects.toThrow('changed')

    responses.set_company_lecturer_block = {
      data: { ...allowedLecturer, blocked: false, version: 1 },
    }
    await expect(setRestriction(ctx, company, snapshot, allowedLecturer)).rejects.toThrow('changed')

    responses.set_company_lecturer_block = {
      data: { ...allowedLecturer, lecturer_id: lecturerBlockedId, blocked: true, version: 1 },
    }
    await expect(setRestriction(ctx, company, snapshot, allowedLecturer)).rejects.toThrow('changed')
  })
})
