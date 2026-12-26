import { expect, type Page } from '@playwright/test'
import { loginAs, optionalEnv, trackErrors, visitRoute } from './helpers'

export async function runAdminRoleCheck(page: Page) {
  const tracker = trackErrors(page)
  const cbwOrgName = optionalEnv('LV_LIVE_CBW_ORG_NAME')

  await loginAs(page, 'admin')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/courses')
  await expect(page.getByRole('heading', { name: 'Kursübersicht' })).toBeVisible()

  await visitRoute(page, '/templates')
  await expect(page.getByRole('heading', { name: 'Kursvorlagen' })).toBeVisible()

  await visitRoute(page, '/admin/lecturer-blocks')
  await expect(page.getByRole('heading', { name: 'Dozentensperren', level: 2 })).toBeVisible()
  await expect(page.getByText('Der Dienst ist nicht erreichbar')).toHaveCount(0)
  if (cbwOrgName) {
    await expect(page.getByLabel('Unternehmen').locator('option', { hasText: cbwOrgName })).toHaveCount(1)
  }

  if (cbwOrgName) {
    await visitRoute(page, '/admin/clients')
    await page.getByLabel('Geladene Unternehmen durchsuchen').fill(cbwOrgName)
    await page.getByRole('button', { name: cbwOrgName }).first().click()
    await expect(page.getByRole('heading', { name: 'Lehrkräfte' })).toBeVisible()
  }

  await visitRoute(page, '/admin/finance')
  await expect(page.getByRole('heading', { name: /Alle Rechnungen|Rechnungsbuch/ })).toBeVisible()

  await visitRoute(page, '/admin/finance/incoming')
  await expect(page.getByRole('heading', { name: 'Eingangsprüfung' })).toBeVisible()

  await visitRoute(page, '/admin/finance/exports')
  await expect(page.getByRole('heading', { name: 'Rechnungen exportieren' })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Finanzauswertung exportieren' })).toBeVisible()

  await visitRoute(page, '/files')
  await expect(page.getByRole('heading', { name: 'Dateibibliothek' })).toBeVisible()

  await visitRoute(page, '/assistance')
  await expect(page.locator('#main-content').getByRole('heading', { name: 'Hilfe & Support' })).toBeVisible()

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/, level: 2 })).toBeVisible()

  tracker.assertClean()
}
