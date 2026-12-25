import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { afterEach, it, expect, vi } from 'vitest'
import {
  adminOverrideTransitions,
  availableStatusTargets,
  desk,
  inbox,
  needsAdminOverride,
  ticket,
  permittedActions,
  ticketDraft,
  createTicket,
  updateTicket,
  type SupportTicket,
} from '../app/lib/support'
import { checkedBrand, uploadLogo } from '../app/lib/portal-brand'
const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
const id = '72965a78-2499-4edd-bddc-4c885caaa430'
const at = '2026-03-29T00:00:00.123221Z'
const row: SupportTicket = {
  id,
  title: 'Frage',
  category: 'account',
  status: 'open',
  priority: 'normal',
  version: 7,
  requester_name: 'Ada',
  assigned_name: null,
  created_at: at,
  updated_at: at,
  mine: true,
  description: 'Anliegen',
  assigned_to: null,
  resolved_at: null,
  closed_at: null,
  can_manage: true,
  can_reopen: false,
  course_run_id: null,
  claim_id: null,
  organisation_id: null,
  messages: [{ id, author_name: 'Ada', body: 'Intern', internal: true, created_at: at }],
  events: [],
  attachments: [{ id, document_id: actor, version_id: id, name: 'Test.pdf', internal: true, created_at: at }],
}
function fixture() {
  const session = { user: { id: actor }, access_token: 'example' } as Session
  const responses: Record<string, unknown> = {
    support_context: {
      can_manage: true,
      staff: [{ id: actor, name: 'Ada' }],
      courses: [],
      claims: [],
      organisations: [],
      report: [],
    },
    support_ticket: row,
    update_support_ticket: id,
    create_support_ticket: id,
  }
  const rpc = vi.fn((...[key]: [string, unknown]) => ({
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: async () => ({ data: responses[key] }),
  }))
  const client = {
    auth: { getSession: vi.fn().mockResolvedValue({ data: { session } }) },
    rpc,
  } as unknown as SupabaseClient
  const ctx = {
    client,
    session,
    signal: new AbortController().signal,
    permissions: ['support.manage'],
    roles: ['admin'],
    zone: 'Europe/Berlin',
  }
  return { ctx, responses, rpc }
}
afterEach(() => vi.unstubAllGlobals())
it('requires profile permission and fresh server support capability before opening staff scope', async () => {
  const { ctx, responses, rpc } = fixture()
  await expect(desk({ ...ctx, permissions: [] }, true)).rejects.toThrow('denied')
  expect(rpc).not.toHaveBeenCalled()
  responses.support_context = { ...(responses.support_context as object), can_manage: false }
  await expect(desk(ctx, true)).rejects.toThrow('denied')
})
it('keeps internal material and other requesters out of the personal view', async () => {
  const { ctx, responses } = fixture()
  const own = await desk(ctx, false)
  const item = await ticket(own, id)
  expect(item.messages).toEqual([])
  expect(item.attachments).toEqual([])
  expect(permittedActions(own, item)).toEqual(['reply', 'attach'])
  responses.support_ticket = { ...row, mine: false }
  await expect(ticket(own, id)).rejects.toThrow('staff_link')
  responses.support_inbox = { items: [responses.support_ticket], next_cursor: null, has_more: false }
  await expect(inbox(own, '', '', null)).rejects.toThrow('denied')
})
it('pins exact IDs and validates timestamp cursors', async () => {
  const { ctx, responses, rpc } = fixture()
  const staff = await desk(ctx, true)
  await expect(ticket(staff, actor)).rejects.toThrow('denied')
  responses.support_inbox = { items: [row], has_more: true, next_cursor: { id, at } }
  await inbox(staff, 'Test', 'active', null)
  expect(rpc).toHaveBeenLastCalledWith(
    'support_inbox',
    expect.objectContaining({ p_scope: 'staff', p_status: 'active', p_search: 'Test', p_limit: 40 }),
  )
  await expect(inbox(staff, '', 'active', { at, id })).rejects.toThrow('cursor')
})
it('uses reviewed revisions and stable request IDs for retries, rejecting invalid transitions', async () => {
  const { ctx, rpc } = fixture()
  const staff = await desk(ctx, true)
  const keys = new Map<string, string>()
  const draft = { ...ticketDraft(row), body: 'Antwort' }
  await updateTicket(staff, row, 'reply', draft, keys)
  await updateTicket(staff, row, 'reply', draft, keys)
  expect(rpc.mock.calls[1]).toEqual(rpc.mock.calls[2])
  expect(rpc).toHaveBeenLastCalledWith(
    'update_support_ticket',
    expect.objectContaining({
      p_ticket_id: id,
      p_action: 'reply',
      p_payload: { body: 'Antwort' },
      p_expected_version: 7,
    }),
  )
  await expect(
    updateTicket(staff, row, 'status', { ...draft, status: 'closed', reason: 'ok' }, keys),
  ).rejects.toThrow('transition')
  await expect(updateTicket(staff, { ...row, status: 'closed' }, 'reply', draft, keys)).rejects.toThrow(
    'denied',
  )
})
it('updates only changed references and forbids unrelated subjects', async () => {
  const { ctx, rpc } = fixture()
  const staff = await desk(ctx, true)
  const linked = { ...row, claim_id: id, course_run_id: actor }
  await updateTicket(staff, linked, 'links', { ...ticketDraft(linked), claim_id: '' }, new Map())
  expect(rpc).toHaveBeenLastCalledWith(
    'update_support_ticket',
    expect.objectContaining({ p_payload: { partial: true, claim_id: null } }),
  )
  await expect(
    createTicket(
      await desk(ctx, false),
      {
        title: 'Test',
        description: '123',
        category: 'account',
        claim_id: id,
        organisation_id: '',
        course_run_id: '',
      },
      actor,
    ),
  ).rejects.toThrow('denied')
})
it('rejects mismatched installation identity and malformed PNG receipts', () => {
  const name = {
    installation_id: actor,
    version: 1,
    name: 'Beispiel',
    short_name: 'B',
    theme_color: '#abcdef',
  }
  expect(() => checkedBrand(name, { installation_id: id, version: 2, png_base64: null })).toThrow(
    'installation_changed',
  )
  expect(() =>
    checkedBrand(name, { installation_id: actor, version: 2, png_base64: 'a'.repeat(80) }),
  ).toThrow('logo')
  expect(() => checkedBrand({ ...name, short_name: null }, null)).toThrow()
})
it('sends only an authorized PNG using the reviewed version with redirects disabled', async () => {
  const { ctx } = fixture()
  const config = { supabaseUrl: 'https://example.invalid/backend', supabasePublishableKey: 'example' }
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGOQTDkBAAHfAUZ76qvRAAAAAElFTkSuQmCC'
  const file = new File([Uint8Array.from(atob(png), (byte) => byte.charCodeAt(0))], 'logo.png', {
    type: 'image/png',
  })
  const send = vi.fn().mockResolvedValue(new Response('conflict', { status: 409 }))
  vi.stubGlobal('fetch', send)
  await expect(uploadLogo({ ...ctx, roles: [] }, config, 1, actor, file)).rejects.toThrow('denied')
  await expect(
    uploadLogo(ctx, config, 1, actor, new File(['not png'], 'logo.png', { type: 'image/png' })),
  ).rejects.toThrow('logo')
  await expect(uploadLogo(ctx, config, 1, actor, file.slice(0, 8, 'image/png') as File)).rejects.toThrow(
    'avatar_image_invalid',
  )
  await expect(uploadLogo(ctx, config, 1, actor, file)).rejects.toThrow('changed')
  expect(send).toHaveBeenCalledOnce()
  expect(String(send.mock.calls[0]![0])).toContain('mode=academy-logo&expected_version=1')
  expect(send.mock.calls[0]![1]).toMatchObject({
    method: 'POST',
    redirect: 'error',
    credentials: 'omit',
    body: file,
  })
})
it('permits permanent deletion only for staff managers with a valid reason and stable retry ID', async () => {
  const { ctx, rpc } = fixture()
  const own = await desk(ctx, false)
  const ownItem = await ticket(own, id)
  expect(permittedActions(own, ownItem)).not.toContain('delete')
  await expect(
    updateTicket(own, row, 'delete', { ...ticketDraft(row), reason: 'Doppeltes Ticket' }, new Map()),
  ).rejects.toThrow('denied')

  const staff = await desk(ctx, true)
  expect(permittedActions(staff, row)).toContain('delete')
  expect(permittedActions(staff, { ...row, status: 'closed' })).toContain('delete')
  const keys = new Map<string, string>()
  await expect(
    updateTicket(staff, row, 'delete', { ...ticketDraft(row), reason: 'abc' }, keys),
  ).rejects.toThrow()
  const draft = { ...ticketDraft(row), reason: '  Doppeltes Ticket  ' }
  await updateTicket(staff, row, 'delete', draft, keys)
  await updateTicket(staff, row, 'delete', draft, keys)
  expect(rpc.mock.calls.at(-2)).toEqual(rpc.mock.calls.at(-1))
  expect(rpc).toHaveBeenLastCalledWith(
    'update_support_ticket',
    expect.objectContaining({
      p_ticket_id: id,
      p_expected_version: 7,
      p_action: 'delete',
      p_payload: { reason: 'Doppeltes Ticket' },
    }),
  )
})

it('sends p_admin_override only for authorized admin/owner direct status transitions', async () => {
  const { ctx, rpc } = fixture()
  expect(adminOverrideTransitions.open).toEqual(['resolved', 'closed'])
  expect(needsAdminOverride('open', 'closed')).toBe(true)
  expect(needsAdminOverride('open', 'in_progress')).toBe(false)
  const nonAdminStaff = await desk(ctx, true, false)
  expect(availableStatusTargets(nonAdminStaff, row)).toEqual([{ status: 'in_progress', override: false }])
  await expect(
    updateTicket(
      nonAdminStaff,
      row,
      'status',
      { ...ticketDraft(row), status: 'closed', reason: 'Direkt' },
      new Map(),
    ),
  ).rejects.toThrow('transition')

  const adminStaff = await desk(ctx, true, true)
  expect(availableStatusTargets(adminStaff, row)).toEqual([
    { status: 'in_progress', override: false },
    { status: 'resolved', override: true },
    { status: 'closed', override: true },
  ])
  await updateTicket(
    adminStaff,
    row,
    'status',
    { ...ticketDraft(row), status: 'closed', reason: 'Direkt geschlossen' },
    new Map(),
  )
  expect(rpc).toHaveBeenLastCalledWith(
    'update_support_ticket',
    expect.objectContaining({
      p_ticket_id: id,
      p_expected_version: 7,
      p_action: 'status',
      p_payload: { status: 'closed', reason: 'Direkt geschlossen' },
      p_admin_override: true,
    }),
  )
})

it('stores support drafts in sessionStorage and purges them on clearPortalQueries()', async () => {
  const { readFileSync } = await import('node:fs')
  const { resolve } = await import('node:path')
  const source = readFileSync(
    resolve(import.meta.dirname, '../app/components/templates/SupportCreate.vue'),
    'utf8',
  )
  expect(source).not.toContain('localStorage')
  expect(source).toContain('sessionStorage')
  expect(source).toContain('registerPortalCacheClearHook')
})
