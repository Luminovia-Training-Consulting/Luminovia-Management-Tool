import { describe, expect, it, vi } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  canCheckCompanySetup,
  companyPage,
  companySetup,
  contactPage,
  employeePage,
  readCompanies,
  readCompanyEmployees,
  readCompanyParticipants,
  type CompanyContext,
} from '../app/lib/company-directory'

const companyId = 'a1000000-0000-4000-8000-000000000001'
const employeeId = 'a1000000-0000-4000-8000-000000000002'
const actor = 'a1000000-0000-4000-8000-000000000003'
const company = {
  id: companyId,
  name: 'Fiktives Unternehmen',
  city: 'Berlin',
  country: 'DE',
  industry: null,
  time_zone: 'Europe/Berlin',
  tags: [],
  archived_at: null,
}
const employee = {
  id: employeeId,
  display_name: 'Beispiel',
  active: true,
  can_manage: true,
  added_at: '2027-01-01T10:00:00.123456Z',
}
const grants = ['organisations.manage', 'users.manage', 'users.roles.manage']
function fixture() {
  const session = { user: { id: actor }, access_token: 'test-session' } as Session
  const setup = vi.fn().mockResolvedValue({ error: null })
  const account = {
    ...employee,
    roles: ['client'],
    email: 'employee@example.invalid',
    luminovia_user_id: null,
    can_assign_roles: true,
    can_resend_setup: true,
  }
  const invoke = vi.fn().mockResolvedValue({ data: { items: [account], total: 1, offset: 0, limit: 25 } })
  const responses: Record<string, unknown> = {
    commission_access: { can_manage_client_memberships: true },
    company_employee_accounts: { items: [employee], has_more: false },
    organisation_directory: [{ organisation_id: companyId }],
  }
  const rpc = vi.fn((route: string) => ({
    setHeader: () => ({ abortSignal: async () => ({ data: responses[route] }) }),
  }))
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const client = {
    rpc,
    auth: { getSession, resetPasswordForEmail: setup },
    functions: { invoke },
  } as unknown as SupabaseClient
  const context: CompanyContext = {
    client,
    session,
    permissions: grants,
    signal: new AbortController().signal,
  }
  return { context, getSession, setup, invoke, rpc, responses, account }
}

describe('company directory and staff boundaries', () => {
  it('only accepts ordered companies and contacts from the selected organisation', () => {
    expect(companyPage([company])).toEqual([company])
    expect(() => companyPage([company], companyId)).toThrow()
    const contact = {
      id: actor,
      organisation_id: companyId,
      name: 'Name',
      email: null,
      position: null,
      phone: null,
      archived_at: null,
      notes: 'excluded',
    }
    expect(contactPage([contact], companyId)[0]).not.toHaveProperty('notes')
    expect(() => contactPage([contact], employeeId)).toThrow()
  })
  it('checks microsecond and descending ID boundaries without retaining private email fields', () => {
    const earlier = {
      ...employee,
      id: actor,
      added_at: '2027-01-01T10:00:00.123455Z',
      email: 'employee@example.invalid',
    }
    expect(employeePage({ items: [earlier], has_more: false }, [employee]).items[0]).not.toHaveProperty(
      'email',
    )
    expect(() => employeePage({ items: [employee], has_more: true }, [employee])).toThrow()
    expect(() => employeePage({ items: [{ ...employee, id: actor }], has_more: true }, [employee])).toThrow()
    expect(() => employeePage({ items: [], has_more: true }, [])).toThrow()
  })
  it('requires organisation and role permissions and the live membership capability', async () => {
    const { context, rpc, responses } = fixture()
    await expect(readCompanies({ ...context, permissions: [] })).rejects.toThrow('denied')
    await expect(
      readCompanyEmployees({ ...context, permissions: ['organisations.manage'] }, companyId, []),
    ).rejects.toThrow('denied')
    expect(rpc).not.toHaveBeenCalled()
    responses.commission_access = { can_manage_client_memberships: false }
    await expect(readCompanyEmployees(context, companyId, [])).rejects.toThrow('denied')
    expect(rpc).toHaveBeenCalledExactlyOnceWith('commission_access', {})
  })
  it('does not open setup for self, archived companies, disabled or protected employees', () => {
    expect(canCheckCompanySetup(company, employee, employeeId)).toBe(false)
    expect(canCheckCompanySetup({ ...company, archived_at: employee.added_at }, employee, actor)).toBe(false)
    expect(canCheckCompanySetup(company, { ...employee, active: false }, actor)).toBe(false)
    expect(canCheckCompanySetup(company, { ...employee, can_manage: false }, actor)).toBe(false)
  })
  it('stops when company membership disappears between review and sending', async () => {
    const { context, responses, setup, invoke } = fixture()
    expect(await companySetup(context, company, employee, 'check')).toBe('eligible')
    expect(setup).not.toHaveBeenCalled()
    responses.organisation_directory = [{ organisation_id: actor }]
    expect(await companySetup(context, company, employee, 'send')).toBe('changed')
    expect(invoke).toHaveBeenCalledTimes(1)
    expect(setup).not.toHaveBeenCalled()
  })
  it('only reads participants for the exact enabled company with course permission', async () => {
    const { context, responses, rpc } = fixture()
    await expect(readCompanyParticipants(context, company)).rejects.toThrow('denied')
    expect(rpc).not.toHaveBeenCalled()
    const ctx = { ...context, permissions: [...grants, 'courses.manage'] }
    for (const access of [
      { organisation_id: actor, standard_enabled: true },
      { organisation_id: companyId, standard_enabled: false },
    ]) {
      responses.company_participant_access = access
      await expect(readCompanyParticipants(ctx, company)).rejects.toThrow('denied')
    }
    expect(rpc).toHaveBeenCalledTimes(2)
    responses.company_participant_access = { organisation_id: companyId, standard_enabled: true }
    responses.company_participants = [
      {
        user_id: actor,
        display_name: 'Test',
        luminovia_user_id: 'LV',
        joined_at: employee.added_at,
        class_name: null,
        company_reference: null,
        email: 'private',
      },
    ]
    const result = await readCompanyParticipants(ctx, company)
    expect(result).toHaveLength(1)
    expect(result[0]).not.toHaveProperty('email')
  })
  it('stops if an employee recipient changes after review', async () => {
    const { context, account, setup } = fixture()
    expect(await companySetup(context, company, employee, 'check')).toBe('eligible')
    account.email = 'replacement@example.invalid'
    expect(await companySetup(context, company, employee, 'send')).toBe('changed')
    expect(setup).not.toHaveBeenCalled()
  })
  it('checks fresh account capability and exact identity', async () => {
    const { context, account, setup } = fixture()
    account.can_resend_setup = false
    expect(await companySetup(context, company, employee, 'send')).toBe('restricted')
    account.can_resend_setup = true
    account.roles = ['lecturer']
    expect(await companySetup(context, company, employee, 'send')).toBe('changed')
    account.roles = ['client']
    account.id = actor
    expect(await companySetup(context, company, employee, 'send')).toBe('changed')
    expect(setup).not.toHaveBeenCalled()
  })
  it('uses the shared setup flow only on explicit send and with its registered recipient', async () => {
    vi.stubGlobal('window', { location: { origin: 'https://example.invalid' } })
    try {
      const { context, invoke, setup } = fixture()
      expect(await companySetup(context, company, employee, 'send')).toBe('requested')
      expect(invoke).toHaveBeenCalledTimes(2)
      expect(setup).toHaveBeenCalledExactlyOnceWith('employee@example.invalid', {
        redirectTo: 'https://example.invalid/auth/callback?setup=1',
      })
    } finally {
      vi.unstubAllGlobals()
    }
  })
})
