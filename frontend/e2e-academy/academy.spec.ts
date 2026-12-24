import { test, expect, type Page } from '@playwright/test'
import { member, memberId, signInAcademy } from './academy-login'
import { actor } from '../e2e/isolated-login'
import { selectUiOption } from '../e2e/helpers/select'

const id = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const person = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const time_zone = 'Europe/Berlin'
const slot = { id: actor, starts_at: '2024-06-07T08:00:00Z', ends_at: '2024-06-07T10:00:00Z' }
async function fixture(page: Page) {
  let corrected = false
  const writes: string[] = []
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'my_course_workspaces':
        return reply({ items: [], next_cursor: null })
      case 'academy_member_roles':
        expect(req.postDataJSON()).toEqual({ p_user_id: memberId })
        return reply({
          roles: [{ role: 'lecturer', organisation_id: null, organisation_name: null }],
          revision: 'a'.repeat(32),
          can_write: true,
          can_grant: true,
        })
      case 'academy_set_management':
        expect(req.postDataJSON()).toEqual({ p_user_id: memberId, p_expected_version: 2, p_enabled: true })
        writes.push(path)
        return reply({ ...member, management_version: 3, management_delegated: true })
      case 'course_workspace':
        return reply({
          id,
          title: 'Kursbeispiel',
          time_zone,
          lms_enabled: true,
          access: {
            lms_enabled: true,
            manager: false,
            staff: true,
            teacher: true,
            client: false,
            learner: false,
          },
          sessions: [{ ...slot, can_check_in: false }],
          resources: [],
        })
      case 'course_session_register':
        expect(req.postDataJSON()).toEqual({ p_run_id: id, p_session_id: actor })
        return reply({
          session_id: actor,
          starts_at: slot.starts_at,
          ends_at: slot.ends_at,
          time_zone,
          evidence: [],
          history: [],
          rows: [
            {
              user_id: person,
              name: 'Kim Beispiel',
              version: corrected ? 3 : 2,
              status: corrected ? 'excused' : 'absent',
              arrival_at: null,
              departure_at: null,
              note: '',
            },
          ],
        })
      case 'save_course_session_attendance':
        expect(req.postDataJSON()).toMatchObject({
          p_run_id: id,
          p_session_id: actor,
          p_user_id: person,
          p_status: 'excused',
          p_expected_version: 2,
          p_reason: 'Entschuldigung erhalten',
        })
        writes.push(path)
        corrected = true
        return reply({ status: 'excused', minutes: 0, version: 3 })
      default:
        return route.fulfill({ status: 403, json: { code: '42501' } })
    }
  })
  return writes
}
async function navigation(page: Page) {
  if ((page.viewportSize()?.width ?? 0) < 768)
    await page.getByRole('button', { name: 'Navigation öffnen' }).click()
  await expect(page.locator('a[href="/timetable"]:visible').first()).toBeVisible()
  return page.locator('a[href="/administration"]:visible').first()
}
test('scoped administration, explicit rights confirmation and licence restrictions', async ({ page }) => {
  const writes = await fixture(page)
  await signInAcademy(page, true)
  await (await navigation(page)).click()
  await expect(page.getByRole('button', { name: 'Konto anlegen' })).toBeVisible()
  await expect(
    page
      .getByRole('navigation', { name: 'Akademie verwalten' })
      .getByRole('link', { name: 'Supportzugriff' }),
  ).toBeVisible()
  await page.getByRole('button', { name: 'Rollen · Kim Beispiel', exact: true }).click()
  await expect(page.getByText('Diese Rolle ist bereits zugewiesen.')).toBeVisible()
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: 'Managementrechte vergeben · Kim Beispiel' }).click()
  expect(writes).toEqual([])
  await page.getByRole('dialog').getByRole('button', { name: 'Managementrechte vergeben' }).click()
  await expect(page.getByText('Konto aktualisiert.')).toBeVisible()
  expect(writes).toEqual(['academy_set_management'])
})
test('unprivileged teacher may correct an assigned register, never manage accounts', async ({ page }) => {
  const writes = await fixture(page)
  await signInAcademy(page, false)
  await expect(await navigation(page)).toHaveCount(0)
  await page.goto('/administration')
  await expect(page.getByText('Kein Zugriff')).toBeVisible()
  await page.goto('/courses?run=' + id + '&view=course')
  await selectUiOption(
    page,
    page.getByRole('combobox', { name: 'Termin', exact: true }),
    /07\.06\.2024.*10:00.*12:00/,
  )
  await page.getByRole('button', { name: 'Korrigieren', exact: true }).click()
  await selectUiOption(page, page.getByRole('combobox', { name: 'Status', exact: true }), 'Entschuldigt')
  await page.getByLabel('Korrekturgrund').fill('Entschuldigung erhalten')
  await page.getByRole('button', { name: 'Anwesenheit speichern' }).click()
  await expect(page.getByRole('group').filter({ hasText: 'Kim Beispiel' })).toContainText('Entschuldigt')
  expect(writes).toEqual(['save_course_session_attendance'])
})
test('grace mode keeps account directory read only', async ({ page }) => {
  const writes = await fixture(page)
  await signInAcademy(page, true, true)
  await page.goto('/administration')
  await expect(page.getByText('Organisationen und Konten sind derzeit nur lesbar.')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Konto anlegen' })).toHaveCount(0)
  await expect(page.getByRole('button', { name: /Managementrechte vergeben/ })).toHaveCount(0)
  expect(writes).toEqual([])
})
