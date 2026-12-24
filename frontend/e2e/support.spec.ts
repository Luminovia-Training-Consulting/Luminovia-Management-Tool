import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'

const id = '72965a78-2499-4edd-bddc-4c885caaa430'
const at = '2026-03-29T00:00:00.123221Z'
const row = {
  id,
  title: 'Frage zum Konto',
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
  messages: [{ id, author_name: 'Ada', body: 'Interner Text', internal: true, created_at: at }],
  events: [],
  attachments: [],
}
test('public help and scoped support remain isolated', async ({ page }) => {
  const unexpected: string[] = []
  let deletedPayload: Record<string, unknown> | undefined
  page.on('pageerror', (error) => unexpected.push(error.message))
  await page.route('**/backend/**', (route) => {
    const request = route.request()
    const path = new URL(request.url()).pathname.split('/').pop()!
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'session_directory':
        return reply(
          request.postDataJSON()?.p_lookup === 'roles' ? ['admin'] : { id: actor, display_name: 'Ada' },
        )
      case 'installation_capabilities':
        return reply({ edition: 'internal', lms_available: true })
      case 'academy_public_branding':
        return reply({
          installation_id: actor,
          name: 'Beispielportal',
          short_name: 'BP',
          theme_color: '#abcdef',
          version: 1,
        })
      case 'academy_public_logo':
        return reply(null)
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'support_context':
        return reply({
          can_manage: true,
          staff: [{ id: actor, name: 'Ada' }],
          courses: [],
          claims: [],
          organisations: [],
          report: [],
        })
      case 'support_inbox':
        return reply({ items: [row], has_more: false, next_cursor: null })
      case 'support_ticket':
        return reply(row)
      case 'update_support_ticket':
        deletedPayload = request.postDataJSON() as Record<string, unknown>
        return reply(id)
    }
    unexpected.push(path)
    return reply(null)
  })
  await page.goto('/help?topic=profile')
  await expect(page.getByRole('heading', { name: 'Mein Profil' })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Beispielportal · Hilfe' })).toBeVisible()
  await page.getByRole('button', { name: 'English' }).click()
  await expect(page.getByRole('link', { name: 'Sign in' })).toBeVisible()
  await signIn(page, ['support.manage'])
  await page.goto('/support')
  await expect(page.locator('#main-content').getByRole('link', { name: 'Support-Posteingang' })).toBeVisible()
  await page.getByRole('link', { name: /Frage zum Konto/ }).click()
  await expect(page.getByRole('button', { name: 'Antworten' })).toBeVisible()
  await expect(page.getByText('Interner Text')).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Interne Notiz' })).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Ticket löschen' })).toHaveCount(0)
  await page.goto('/admin/platform/support')
  const statusGroup = page.getByRole('group', { name: 'Statusübersicht' })
  for (const name of ['Aktiv', 'Rückmeldung', 'Abgeschlossen', 'Alle'])
    await expect(statusGroup.getByRole('button', { name, exact: true })).toBeVisible()
  await statusGroup.getByRole('button', { name: 'Alle', exact: true }).click()
  await expect(page).toHaveURL(/status=$|status$/)
  await expect(page.getByRole('link', { name: /Frage zum Konto/ })).toBeVisible()
  await page.getByRole('searchbox', { name: 'Tickets suchen' }).fill('Konto')
  await expect(page.getByRole('link', { name: /Frage zum Konto/ })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Meine Tickets' })).toBeVisible()
  await page.goto('/support?new=1')
  await expect(page.getByRole('button', { name: 'Ticket erstellen' })).toBeDisabled()
  await page.goto('/admin/platform/support/' + id)
  await expect(page.getByText('Interner Text')).toBeVisible()
  await page.getByRole('button', { name: 'Weitere Aktionen' }).click()
  await page.getByRole('menuitem', { name: 'Interne Notiz' }).click()
  await page.getByLabel('Nur für das Supportteam').fill('Entwurf')
  await page.getByRole('button', { name: 'Abbrechen' }).click()
  await page.getByRole('button', { name: 'Weitere Aktionen' }).click()
  await page.getByRole('menuitem', { name: 'Ticket löschen' }).click()
  const confirmDelete = page.getByRole('button', { name: 'Ticket endgültig löschen' })
  await expect(confirmDelete).toBeDisabled()
  await page.getByLabel('Begründung (mindestens 5 Zeichen)').fill('Doppeltes Ticket')
  await expect(confirmDelete).toBeDisabled()
  await page.getByRole('checkbox', { name: 'Endgültige Löschung bestätigen' }).click()
  await expect(confirmDelete).toBeEnabled()
  await confirmDelete.click()
  await expect(page).toHaveURL(/\/admin\/platform\/support$/)
  expect(deletedPayload).toMatchObject({
    p_ticket_id: id,
    p_expected_version: 7,
    p_action: 'delete',
    p_payload: { reason: 'Doppeltes Ticket' },
  })
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  expect(unexpected).toEqual([])
})
