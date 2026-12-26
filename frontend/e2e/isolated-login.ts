import { expect, type Page } from '@playwright/test'
export const actor = '86027c97-4536-4518-878d-37aaf37a3c30'
export async function signIn(
  page: Page,
  permissions = ['courses.manage'],
  customInstallation = false,
  heading = 'Übersicht',
  customOverview = false,
) {
  const id = actor
  const user = {
    id,
    email: 'profile@example.invalid',
    app_metadata: {},
    user_metadata: {},
    aud: 'authenticated',
    role: 'authenticated',
    factors: [],
  }
  const encode = (o: object) => Buffer.from(JSON.stringify(o)).toString('base64url')
  const token = [
    encode({ alg: 'HS256', typ: 'JWT' }),
    encode({ sub: id, exp: Math.floor(Date.now() / 1000) + 3600, aal: 'aal1', role: 'authenticated' }),
    encode({ fixture: true }),
  ].join('.')
  await page.route('**/backend/**', async (route) => {
    const path = new URL(route.request().url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'ui_preferences':
        return reply({ theme: 'system', language: 'de', sidebar_collapsed: false, version: 0 })
      case 'notification_inbox':
        return reply({
          items: [],
          unread_count: 0,
          as_of: new Date().toISOString(),
          quiet_active: false,
          attention_count: 0,
        })
      case 'dashboard_preferences':
      case 'session_directory':
      case 'get_my_calendar_color_preferences':
      case 'course_library':
        if (customOverview || new URL(page.url()).pathname !== '/') return route.fallback()
        if (path === 'course_library') return reply([])
        if (path === 'session_directory') {
          const lookup = route.request().postDataJSON()?.p_lookup
          if (lookup === 'roles') return reply([])
          if (lookup === 'profile')
            return reply({
              id,
              active: true,
              display_name: 'Test',
              luminovia_user_id: null,
              bio_de: null,
              bio_en: null,
              phone: null,
              time_zone: 'Europe/Berlin',
            })
          return route.fallback()
        }
        if (path === 'get_my_calendar_color_preferences') return reply(null)
        return reply({
          widget_order: ['teaching_day', 'activity', 'contracts', 'files', 'followups'],
          hidden_widgets: [],
          version: 0,
        })
      case 'announcements':
        return route.request().postDataJSON().p_limit === 3
          ? reply({ items: [], as_of: new Date().toISOString(), has_more: false, next_cursor: null })
          : route.fallback()
      case 'installation_capabilities':
        return customInstallation ? route.fallback() : reply({ edition: 'internal', lms_available: true })
      case 'academy_public_branding':
      case 'academy_public_logo':
      case 'profile_avatar':
        return reply(null)
      case 'human-login':
        return reply({ access_token: token, refresh_token: 'isolated' })
      case 'user':
        return reply(user)
      case 'portal_access':
        return reply(true)
      case 'get_my_permissions':
        return reply(permissions)
      case 'portal_bootstrap':
        if (customOverview || customInstallation) return reply(null)
        return reply({
          access: true,
          permissions,
          capabilities: { edition: 'internal', lms_available: true },
          directory: null,
          preferences: null,
          avatar: null,
        })
      case 'events':
        return route.fulfill({
          status: 200,
          contentType: 'text/event-stream',
          body: ': ok\n\n',
        })
      default:
        return route.fallback()
    }
  })
  await page.goto('/login')
  await page.getByLabel('E-Mail-Adresse').fill(user.email)
  await page.locator('#password').fill('Test-only-passphrase')
  await page.getByRole('button', { name: 'Anmelden', exact: true }).click()
  if (heading) await expect(page.getByRole('heading', { name: heading })).toBeVisible({ timeout: 15000 })
}
