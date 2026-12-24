import { it, expect, vi, afterEach } from 'vitest'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import {
  readAppearance,
  saveAppearance,
  saveName,
  retention,
  readPreference,
  savePreference,
} from '../app/lib/account-settings'
import { savePortalEmail, savePortalPassword } from '../app/lib/portal-setup'
import { reorderLayout, authenticatorAvailable } from '../app/lib/account-settings'
import { defaultDashboardPreferences } from '../shared/settings/personal-schema'
import { clearPortalQueries } from '../app/lib/query-client'
const session = { user: { id: 'actor', email: 'actor@example.invalid' }, access_token: 'sample' } as Session
function setup() {
  const responses: Record<string, unknown> = {}
  const rpc = vi.fn((...[key]: [string, unknown]) => ({
    setHeader: vi.fn().mockReturnThis(),
    abortSignal: async () => ({ data: responses[key] }),
  }))
  const getSession = vi.fn().mockResolvedValue({ data: { session } })
  const client = { auth: { getSession }, rpc } as unknown as SupabaseClient
  return {
    ctx: {
      session,
      client,
      signal: new AbortController().signal,
      permissions: [],
      academy: false,
      writable: true,
    },
    rpc,
    getSession,
    responses,
  }
}
afterEach(() => {
  clearPortalQueries()
  vi.unstubAllGlobals()
})
it('preserves retired widget slots and saved hidden rows when swapping active widgets', async () => {
  const { ctx, rpc, responses } = setup()
  const draft = reorderLayout({ ...defaultDashboardPreferences, hidden_widgets: ['activity', 'followups'] })
  expect(draft.widget_order).toEqual(['followups', 'activity', 'contracts', 'files', 'teaching_day'])
  expect(defaultDashboardPreferences.widget_order[0]).toBe('teaching_day')
  responses.save_dashboard_preferences = { ...draft, version: 1 }
  await savePreference(ctx, 'dashboard_preferences', draft)
  expect(rpc).toHaveBeenCalledWith('save_dashboard_preferences', {
    p_expected_version: 0,
    p_payload: { widget_order: draft.widget_order, hidden_widgets: draft.hidden_widgets },
  })
})
it('requires explicit MFA self-service authorization and a writable installation', async () => {
  const { ctx, responses, rpc } = setup()
  ctx.academy = true
  expect(await authenticatorAvailable(ctx)).toBe(false)
  clearPortalQueries()
  responses.authenticator_settings_available = true
  expect(await authenticatorAvailable(ctx)).toBe(true)
  ctx.writable = false
  expect(await authenticatorAvailable(ctx)).toBe(false)
  expect(rpc).toHaveBeenCalledTimes(2)
})
const appearance = { theme: 'dark', language: 'de', version: 3 } as const
it('keeps internal sidebar settings out of partial saves', async () => {
  const { ctx, rpc, responses } = setup()
  responses.save_ui_preferences = { ...appearance, sidebar_collapsed: true }
  await saveAppearance(ctx, appearance)
  expect(rpc).toHaveBeenCalledWith('save_ui_preferences', { p_patch: { theme: 'dark', language: 'de' } })
  await expect(saveName(ctx, 'New')).rejects.toThrow('denied')
})
it('uses only Academy services and blocks grace writes', async () => {
  const { ctx, rpc, responses } = setup()
  ctx.academy = true
  responses.academy_personal_settings = { display_name: 'Test', appearance }
  expect(await readAppearance(ctx)).toEqual(responses.academy_personal_settings)
  await expect(readPreference(ctx, 'notification_preferences')).rejects.toThrow('denied')
  ctx.writable = false
  await expect(saveName(ctx, 'Test')).rejects.toThrow('denied')
  await expect(saveAppearance(ctx, appearance)).rejects.toThrow('denied')
  expect(await retention(ctx)).toBeNull()
  expect(rpc).toHaveBeenCalledTimes(1)
})
it('preserves older optional notification fields and requires version advancement', async () => {
  const { ctx, rpc, responses } = setup()
  const fields = { chat: true, forum: false, job_updates: false, reminders: true }
  responses.save_notification_preferences = { ...fields, version: 2 }
  await expect(savePreference(ctx, 'notification_preferences', { ...fields, version: 2 })).rejects.toThrow(
    'changed',
  )
  expect(rpc).toHaveBeenCalledWith('save_notification_preferences', {
    p_payload: fields,
    p_expected_version: 2,
  })
})
it('rejects invalid quiet hours before saving', async () => {
  const { ctx, rpc } = setup()
  await expect(
    savePreference(ctx, 'delivery_preferences', {
      email_enabled: true,
      quiet_start: '18:00',
      quiet_end: '18:00',
      version: 3,
      time_zone: 'Europe/Berlin',
    }),
  ).rejects.toThrow()
  expect(rpc).not.toHaveBeenCalled()
})
it('allows overnight attention windows starting at version zero', async () => {
  const { ctx, rpc, responses } = setup()
  const fields = { enabled: true, start_time: '22:00', end_time: '06:00', time_zone: 'Europe/Berlin' }
  responses.save_attention_preferences = { ...fields, version: 1 }
  await savePreference(ctx, 'attention_preferences', { ...fields, version: 0 })
  expect(rpc).toHaveBeenCalledWith('save_attention_preferences', { p_payload: fields, p_expected_version: 0 })
})
it('pins native email verification and rejects the wrong receipt', async () => {
  const { ctx } = setup()
  const send = vi
    .fn()
    .mockResolvedValueOnce(Response.json({ id: 'actor', email: session.user.email }))
    .mockResolvedValueOnce(Response.json({ id: 'other' }))
  vi.stubGlobal('fetch', send)
  const change = (email: string) =>
    savePortalEmail(ctx.client, session, 'https://example.invalid', 'public', email)
  await expect(change('actor@example.invalid')).rejects.toThrow()
  expect(send).not.toHaveBeenCalled()
  expect(await change('next@example.invalid')).toBe('pending')
  expect(send).toHaveBeenCalledWith(
    'https://example.invalid/auth/v1/user',
    expect.objectContaining({
      method: 'PUT',
      body: JSON.stringify({ email: 'next@example.invalid' }),
      headers: expect.objectContaining({ Authorization: 'Bearer sample' }),
    }),
  )
  await expect(change('next@example.invalid')).rejects.toThrow()
})
it('rejects a changed session after native password update without restoring it', async () => {
  const { ctx, getSession } = setup()
  vi.stubGlobal('fetch', async () => {
    getSession.mockResolvedValue({ data: { session: null } })
    return Response.json({ id: 'actor' })
  })
  await expect(
    savePortalPassword(ctx.client, session, 'https://example.invalid', 'public', 'Sample1!'),
  ).rejects.toThrow('session_changed')
})
