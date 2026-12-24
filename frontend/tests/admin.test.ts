import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { it, expect, vi } from 'vitest'
import {
  adminLinks,
  clearCachedAdmin,
  peekCachedAdmin,
  setCachedAdmin,
  updateLmsSetting,
  readLmsSetting,
} from '../app/lib/admin'
import { auditRange, auditPage, auditExport } from '../app/lib/admin-audit'
import { mailConfig, mailPayload, transportDraft, retryDelivery, type Delivery } from '../app/lib/admin-mail'
import { clearPortalQueries } from '../app/lib/query-client'
import {
  readBrand,
  saveBrand,
  parseCustomerDraft,
  readCustomer,
  readCustomerFile,
  customerIssue,
} from '../app/lib/admin-brand'
import { provisionCompany } from '../app/lib/people-management'
import { availableProtocols, saveMail, testMail } from '../app/lib/admin-mail'
import { supportAccess, type GrantList } from '../app/lib/academy-access'
import { deletionStatus, deletionResources, resumeDeletionOperation } from '../app/lib/admin-deletions'
import { customerVisibility } from '../app/lib/customer-visibility'
import { publishBrand } from '../app/lib/academy-brand'
import { contactPrivacy, topicPrivacy } from '../app/lib/profile-privacy'
import { readAvatar, selectAvatar } from '../app/lib/profile-avatar'
import {
  managedProfile,
  editProfileAllowed,
  accountApi,
  changeScopes,
  issueToken,
  revokeToken,
} from '../app/lib/managed-account'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const id = '72965a78-2499-4edd-bddc-4c885caaa430'
const accountRow = {
  id,
  luminovia_user_id: null,
  display_name: 'Test',
  bio_de: null,
  bio_en: null,
  country: 'DE',
  account: {
    id,
    luminovia_user_id: null,
    display_name: 'Test',
    roles: ['lecturer'],
    active: true,
    can_change_active: true,
    can_assign_roles: true,
  },
}
const at = '2026-03-29T00:00:00.123221Z'
function fixture() {
  const session = { user: { id: actor }, access_token: 'example' } as Session
  const responses: Record<string, unknown> = {}
  const rpc = vi.fn((...[key]: [string, unknown]) => ({
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: async () => ({ data: responses[key] }),
  }))
  const invoke = vi.fn().mockResolvedValue({ data: { status: 'sent' } })
  const client = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    rpc,
    functions: { invoke },
  } as unknown as SupabaseClient
  const ctx = {
    client,
    session,
    signal: new AbortController().signal,
    permissions: [
      'users.manage',
      'users.roles.manage',
      'organisations.manage',
      'mail.settings.manage',
      'audit.activity.read',
    ],
    roles: ['admin'],
    zone: 'Europe/Berlin',
  }
  return { ctx, responses, rpc, invoke }
}
const filter = {
  zone: 'Europe/Berlin',
  from: '2026-03-29',
  to: '2026-03-29',
  action: 'changed',
  search: 'Ada',
}
const event = {
  id,
  action: 'changed',
  actor_name: 'Ada',
  resource_id: actor,
  created_at: at,
  untrusted_detail: 'private',
}
it('exposes independent directory, activity, and platform authority without enabling unsupported resets', () => {
  expect(adminLinks(['guest'], [])).toEqual([])
  expect(adminLinks(['management'], ['audit.activity.read']).map((item) => item.to)).toContain('/admin/audit')
  expect(adminLinks(['management'], ['organisations.manage']).map((item) => item.to)).toContain(
    '/admin/lecturer-blocks',
  )
  expect(adminLinks(['admin'], ['organisations.manage']).map((item) => item.to)).toContain(
    '/admin/lecturer-blocks',
  )
  expect(adminLinks(['management'], ['users.manage']).map((item) => item.to)).not.toContain(
    '/admin/lecturer-blocks',
  )
  expect(adminLinks(['management'], ['users.manage']).map((item) => item.to)).not.toContain(
    '/admin/platform/lms',
  )
  expect(adminLinks(['admin'], []).map((item) => item.to)).not.toContain('/admin/reset')
  const jobLinks = adminLinks(['management'], ['jobs.manage'])
  expect(jobLinks.find((item) => item.to === '/control-center')?.area).toBe('operations')
  expect(jobLinks.find((item) => item.to === '/admin/assignment-customer')?.area).toBe('operations')
})
it('uses half-open local dates, preserving the DST transition and rejecting wide or reversed windows', () => {
  const range = auditRange(filter)
  expect(range).toMatchObject({ p_from: '2026-03-28T23:00:00.000Z', p_to: '2026-03-29T22:00:00.000Z' })
  for (const to of ['2026-03-28', '2026-02-31', '2026-07-01'])
    expect(() => auditRange({ ...filter, to })).toThrow('range')
})
it('binds a managed profile edit to the target, authority and loaded snapshot', async () => {
  const { ctx, rpc, responses } = fixture()
  const original = { display_name: 'Test', locale: 'de' as const, time_zone: 'UTC' }
  const draft = { ...original, display_name: 'Neuer Name' }
  const manager = { ...ctx, roles: ['management'] }
  expect(
    editProfileAllowed(manager, {
      ...accountRow,
      account: { ...accountRow.account, roles: ['lecturer', 'admin'] },
    }),
  ).toBe(false)
  expect(editProfileAllowed({ ...ctx, permissions: ['users.manage'] }, accountRow)).toBe(false)
  await expect(
    managedProfile(manager, accountRow, { original, draft: { ...draft, time_zone: 'Not/AZone' } }),
  ).rejects.toThrow()
  expect(rpc).not.toHaveBeenCalled()
  responses.save_managed_profile = draft
  await managedProfile(manager, accountRow, { original, draft })
  expect(rpc).toHaveBeenCalledWith('save_managed_profile', {
    p_user_id: id,
    p_payload: draft,
    p_expected: original,
  })
})
it('rejects unauthorized API grants and unreviewed tokens before dispatch', async () => {
  const { ctx, rpc, responses } = fixture()
  const snapshot = { eligible: true, scopes: ['planning.read' as const], tokens: [] }
  await expect(accountApi({ ...ctx, roles: ['management'] }, accountRow)).rejects.toThrow('denied')
  await expect(
    changeScopes(ctx, accountRow, { ...snapshot, eligible: false }, ['planning.read']),
  ).rejects.toThrow('denied')
  await expect(issueToken(ctx, accountRow, snapshot, ['planning.write'], 'Test', 1)).rejects.toThrow('denied')
  await expect(issueToken(ctx, accountRow, snapshot, ['planning.read'], 'Test', 91)).rejects.toThrow()
  await expect(revokeToken(ctx, accountRow, snapshot, actor)).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  responses.set_account_api_access = { ...snapshot, scopes: [] }
  await changeScopes(ctx, accountRow, snapshot, [])
  expect(rpc).toHaveBeenCalledWith('set_account_api_access', {
    p_user_id: id,
    p_scopes: [],
    p_expected_scopes: ['planning.read'],
  })
})
it('keeps global and organisation disclosure policies separate and matches the reviewed revision', async () => {
  const { ctx, rpc, responses } = fixture()
  await expect(customerVisibility(ctx)).rejects.toThrow('denied')
  const policy = { mode: 'inherit' as const, lead_hours: 168, revision: 5 }
  await expect(customerVisibility({ ...ctx, permissions: ['jobs.manage'] }, id, policy)).rejects.toThrow(
    'denied',
  )
  ctx.permissions.push('jobs.manage')
  await expect(customerVisibility(ctx, undefined, policy)).rejects.toThrow()
  expect(rpc).not.toHaveBeenCalled()
  responses.save_organisation_assignment_customer_settings = { ...policy, revision: 6 }
  await customerVisibility(ctx, id, policy)
  expect(rpc).toHaveBeenCalledWith('save_organisation_assignment_customer_settings', {
    p_mode: 'inherit',
    p_organisation_id: id,
    p_lead_hours: 168,
    p_expected_revision: 5,
  })
})
it('pins Academy branding and secure links to the same installation, actor and two versions', async () => {
  const { ctx, responses, rpc } = fixture()
  const local = { ...ctx, academy: { branding: true, writable: true, installationId: id } }
  const links = {
    installation_id: id,
    version: 3,
    privacy_url: null,
    support_url: null,
    legal_url: null,
    terms_url: null,
  }
  const draft = {
    name: 'Schule',
    short_name: 'S',
    theme_color: '#aaccee',
    privacy_url: '',
    support_url: 'https://example.invalid/',
    legal_url: '',
    terms_url: '',
  }
  await expect(
    publishBrand(local, { ...draft, support_url: 'javascript:bad' }, 2, links, false),
  ).rejects.toThrow()
  await expect(
    publishBrand({ ...local, academy: { ...local.academy, writable: false } }, draft, 2, links, false),
  ).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  const branding = {
    installation_id: id,
    version: 3,
    name: draft.name,
    short_name: draft.short_name,
    theme_color: draft.theme_color,
  }
  responses.save_academy_white_label = {
    branding,
    links: { ...links, version: 4, support_url: draft.support_url },
  }
  expect((await publishBrand(local, draft, 2, links, false)).branding.name).toBe('Schule')
  expect(rpc).toHaveBeenCalledWith(
    'save_academy_white_label',
    expect.objectContaining({ p_expected_brand_version: 2, p_expected_links_version: 3 }),
  )
  branding.installation_id = actor
  await expect(publishBrand(local, draft, 2, links, false)).rejects.toThrow('changed')
})
it('sends only reviewed consent flags and allows withdrawing expertise visibility', async () => {
  const { ctx, rpc, responses } = fixture()
  const contact = {
    can_share: true,
    version: 5,
    email_visible: false,
    phone_visible: true,
    email_address: 'test@example.invalid',
    phone_number: '012345',
  }
  await expect(contactPrivacy(ctx, { ...contact, can_share: false })).rejects.toThrow('denied')
  responses.save_contact_visibility_preferences = { ...contact, version: 6 }
  await contactPrivacy(ctx, contact)
  expect(rpc).toHaveBeenCalledWith('save_contact_visibility_preferences', {
    p_payload: { phone_visible: true, email_visible: false },
    p_expected_version: 5,
  })
  await expect(topicPrivacy(ctx, { visible: true, version: 4, can_share: false })).rejects.toThrow('denied')
  responses.save_profile_topic_preferences = { visible: false, version: 5, can_share: false }
  await topicPrivacy(ctx, { visible: false, version: 4, can_share: false })
})
it('checks selected avatar before write and requires the exact gateway version before preview', async () => {
  const { ctx, rpc, responses } = fixture()
  const config = { supabaseUrl: 'https://example.invalid/backend', supabasePublishableKey: 'public' }
  responses.profile_avatar = { version_id: actor, updated_at: at }
  await expect(selectAvatar(ctx, config, id)).rejects.toThrow('changed')
  expect(rpc).toHaveBeenCalledTimes(1)
  const send = vi
    .fn()
    .mockResolvedValue(
      new Response('wrong', { headers: { 'Content-Type': 'image/png', 'X-Avatar-Version': actor } }),
    )
  vi.stubGlobal('fetch', send)
  try {
    await expect(readAvatar(ctx, config, id)).rejects.toThrow()
  } finally {
    vi.unstubAllGlobals()
  }
})
it('reads deletion receipts and authorized resources only by GET, without accepting a change of kind', async () => {
  const { ctx, invoke } = fixture()
  await expect(deletionStatus({ ...ctx, roles: [] })).rejects.toThrow('denied')
  expect(invoke).not.toHaveBeenCalled()
  const yes = { data: { can_admin: true, kinds: ['course_template'] } }
  invoke.mockResolvedValueOnce({ data: { can_admin: false, kinds: ['course_template'] } })
  await expect(deletionStatus(ctx)).rejects.toThrow('denied')
  invoke.mockResolvedValueOnce(yes).mockResolvedValueOnce({
    data: { items: [{ operation_id: actor, id, kind: 'course_template', status: 'pending' }] },
  })
  expect((await deletionStatus(ctx)).items[0]?.status).toBe('pending')
  invoke.mockResolvedValueOnce(yes)
  await expect(deletionResources(ctx, 'account', '')).rejects.toThrow('denied')
  const item = { id, kind: 'course_template', label: 'Kurs', owner_label: '', can_delete: true }
  invoke.mockResolvedValueOnce(yes).mockResolvedValueOnce({ data: { items: [item], next_cursor: id } })
  expect((await deletionResources(ctx, 'course_template', 'Test & mehr')).items[0]).toHaveProperty(
    'can_delete',
    true,
  )
  invoke
    .mockResolvedValueOnce(yes)
    .mockResolvedValueOnce({ data: { items: [{ ...item, kind: 'account' }], next_cursor: null } })
  await expect(deletionResources(ctx, 'course_template', '')).rejects.toThrow('changed')
  for (const [path, opts] of invoke.mock.calls) {
    expect(path).toMatch(/^accounts\/v1\/deletions\/(access|operations|resources\?kind=course_template&)/)
    expect(opts.method).toBe('GET')
    expect(opts).not.toHaveProperty('body')
  }
})
it('binds log rows and JSON to the requested filter, strips arbitrary fields and rejects rogue cursors', async () => {
  const { ctx, responses, rpc } = fixture()
  const request = auditRange(filter)
  const data = { from: request.p_from, to: request.p_to, items: [event] }
  const page = { ...data, actions: ['changed'], has_more: true, next_cursor: { id, at } }
  responses.admin_audit_events = page
  await expect(auditPage({ ...ctx, permissions: [] }, request)).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  expect((await auditPage(ctx, request)).items[0]).not.toHaveProperty('untrusted_detail')
  responses.admin_audit_events = { ...page, next_cursor: { id: actor, at } }
  await expect(auditPage(ctx, request)).rejects.toThrow('cursor')
  responses.export_admin_audit_events = { ...data, format: 'luminovia.audit.export', version: 1 }
  expect((await auditExport(ctx, request)).items[0]).not.toHaveProperty('untrusted_detail')
  await expect(auditExport(ctx, { ...request, p_action: 'unexpected' })).rejects.toThrow('window')
})
it('binds the LMS switch to the exact reviewed version and admin role', async () => {
  const { ctx, responses, rpc } = fixture()
  const current = { enabled: true, version: 4 }
  responses.platform_lms_settings = current
  await expect(readLmsSetting({ ...ctx, roles: ['management'] })).rejects.toThrow('denied')
  expect(await readLmsSetting(ctx)).toEqual(current)
  responses.set_platform_lms_enabled = { enabled: false, version: 5 }
  expect((await updateLmsSetting(ctx, current)).enabled).toBe(false)
  expect(rpc).toHaveBeenLastCalledWith('set_platform_lms_enabled', {
    p_enabled: false,
    p_expected_version: 4,
  })
  responses.set_platform_lms_enabled = { enabled: false, version: 6 }
  await expect(updateLmsSetting(ctx, current)).rejects.toThrow('changed')
})
it('reuses the company request ID and requires both the create and membership grants', async () => {
  const { ctx, responses, rpc } = fixture()
  responses.commission_access = { can_manage_client_memberships: false }
  await expect(provisionCompany(ctx, 'Beispiel', id)).rejects.toThrow()
  responses.commission_access = { can_manage_client_memberships: true }
  responses.create_account_organisation = actor
  expect(await provisionCompany(ctx, ' Beispiel ', id)).toBe(actor)
  expect(rpc).toHaveBeenLastCalledWith('create_account_organisation', {
    p_name: 'Beispiel',
    p_request_id: id,
  })
})
it('does not disclose stored credentials or silently forward them to a changed mail server', async () => {
  const { ctx, responses } = fixture()
  const transport = {
    enabled: true,
    host: 'test.example.invalid',
    security: 'implicit_tls',
    credentials_configured: true,
    last_test: null,
    password: 'discarded',
  }
  responses.get_mail_configuration = {
    version: 2,
    smtp: { ...transport, port: 465, sender_name: 'Test', sender_email: 'a@b.invalid' },
    imap: { ...transport, port: 993 },
  }
  const config = await mailConfig(ctx)
  expect(config.smtp).not.toHaveProperty('password')
  const draft = { smtp: transportDraft(config, 'smtp'), imap: transportDraft(config, 'imap') }
  expect(mailPayload(config, draft).p_smtp).not.toHaveProperty('password')
  const grace = { ...ctx, permissions: [], roles: [], academy: { installationId: actor, writable: false } }
  expect(availableProtocols(grace)).toEqual(['smtp'])
  expect(mailPayload(config, draft, true).p_imap).toEqual({ enabled: false })
  expect(await mailConfig(grace)).toEqual(config)
  await expect(saveMail(grace, config, draft)).rejects.toThrow('denied')
  await expect(testMail(grace, 'smtp')).rejects.toThrow('denied')
  await expect(testMail({ ...grace, academy: { ...grace.academy, writable: true } }, 'imap')).rejects.toThrow(
    'denied',
  )
  draft.smtp.host = 'changed.example.invalid'
  await expect(async () => mailPayload(config, draft)).rejects.toThrow('credentials')
})
it('restricts dedicated support to the configured installation, authorized action and grant', async () => {
  const { ctx, rpc, responses } = fixture()
  const local = { ...ctx, academy: { installationId: id, writable: true } }
  const list: GrantList = {
    action: 'list',
    installation_id: id,
    can_manage: true,
    can_issue: true,
    can_read: false,
    grants: [],
  }
  await expect(supportAccess(ctx, { p_action: 'list' })).rejects.toThrow('denied')
  await expect(supportAccess(local, { p_action: 'read', p_payload: { id } }, list)).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  responses.academy_support_access = { ...list, installation_id: actor }
  await expect(supportAccess(local, { p_action: 'list' })).rejects.toThrow('changed')
  responses.academy_support_access = list
  expect(await supportAccess(local, { p_action: 'list' })).toEqual(list)
  const input = {
    p_action: 'grant' as const,
    p_payload: {
      id,
      recipient_email: 'test@example.invalid',
      scope: 'course' as const,
      purpose: 'Testdiagnose',
      duration_minutes: 60,
      course_id: actor,
    },
  }
  await expect(supportAccess(local, input, { ...list, can_issue: false })).rejects.toThrow('denied')
  responses.academy_support_access = { action: 'grant', installation_id: id, id: actor }
  await expect(supportAccess(local, input, list)).rejects.toThrow('changed')
  responses.academy_support_access = { action: 'grant', installation_id: id, id }
  expect(await supportAccess(local, input, list)).toEqual(responses.academy_support_access)
})
it('blocks uncertain or stale retries, passing a stable idempotency key on confirmed invitation failure', async () => {
  const { ctx, responses, invoke } = fixture()
  const row: Delivery = {
    id,
    kind: 'invitation',
    status: 'failed',
    recipient: 'Ada@example.invalid',
    failed_at: at,
    created_at: at,
    retry_allowed: true,
    error_code: null,
  }
  await expect(retryDelivery(ctx, { ...row, status: 'uncertain' }, actor)).rejects.toThrow('denied')
  responses.mail_delivery_failures = [{ ...row, recipient: 'different@example.invalid' }]
  await expect(retryDelivery(ctx, row, actor)).rejects.toThrow('changed')
  expect(invoke).not.toHaveBeenCalled()
  responses.mail_delivery_failures = [row]
  expect(await retryDelivery(ctx, row, actor)).toBe('sent')
  expect(invoke).toHaveBeenCalledWith(
    'accounts/v1/invitations/' + id + '/retry',
    expect.objectContaining({
      method: 'POST',
      body: { email: 'ada@example.invalid', idempotency_key: actor },
    }),
  )
})
it('rejects mismatched branding, missing confirmation and customer settings without admin authority', async () => {
  const { ctx, responses, rpc } = fixture()
  const fields = { name: 'Beispiel', short_name: 'B', theme_color: '#abcdef' }
  await expect(readCustomer({ ...ctx, roles: ['management'] }, actor)).rejects.toThrow('denied')
  await expect(saveBrand(ctx, null, fields, '')).rejects.toThrow('confirmation')
  expect(rpc).not.toHaveBeenCalled()
  const item = { ...fields, version: 1, installation_id: id }
  responses.academy_public_branding = item
  const current = await readBrand(ctx)
  responses.save_academy_public_branding = { ...item, version: 2, installation_id: actor }
  await expect(saveBrand(ctx, current, fields, fields.name)).rejects.toThrow('changed')
  expect(() => parseCustomerDraft('{"unknown":"property"}')).toThrow()
})
it('distinguishes malformed customer files without reflecting input into diagnostics', async () => {
  await expect(readCustomerFile(new File([new Uint8Array([0xff])], 'kunde.json'))).rejects.toThrow('encoding')
  await expect(readCustomerFile(new File(['{}'], 'kunde.txt'))).rejects.toThrow('extension')
  const issue = customerIssue(new SyntaxError('sensitive input at position 6 (line 2 column 4)'))
  expect(issue).toContain('JSON_SYNTAX · Zeile 2, Spalte 4')
  expect(issue).not.toContain('sensitive')
  expect(customerIssue({ code: '40001' })).toContain('REVISION_CHANGED')
})

it('caches admin zone/roles per user and permissions and clears on clearPortalQueries', () => {
  clearCachedAdmin()
  setCachedAdmin(actor, ['users.manage'], ['admin'], 'Europe/Berlin')
  expect(peekCachedAdmin(actor, ['users.manage'])).toEqual({ roles: ['admin'], zone: 'Europe/Berlin' })
  expect(peekCachedAdmin(actor, ['jobs.manage'])).toBeUndefined()
  clearPortalQueries()
  expect(peekCachedAdmin(actor, ['users.manage'])).toBeUndefined()
})

it('reuses preloadedFailures during retryDelivery and resumes non-completed deletions only', async () => {
  const { ctx, rpc, invoke } = fixture()
  const row: Delivery = {
    id,
    kind: 'invitation',
    status: 'failed',
    recipient: 'Ada@example.invalid',
    failed_at: at,
    created_at: at,
    retry_allowed: true,
    error_code: null,
  }
  expect(await retryDelivery(ctx, row, actor, [row])).toBe('sent')
  expect(rpc).not.toHaveBeenCalled()

  invoke.mockResolvedValueOnce({
    data: { operation_id: actor, id, kind: 'course_template', status: 'pending' },
  })
  const resumed = await resumeDeletionOperation(ctx, {
    operation_id: actor,
    id,
    kind: 'course_template',
    status: 'failed',
  })
  expect(resumed.status).toBe('pending')
  await expect(
    resumeDeletionOperation(ctx, {
      operation_id: actor,
      id,
      kind: 'course_template',
      status: 'completed',
    }),
  ).rejects.toThrow('denied')
})
