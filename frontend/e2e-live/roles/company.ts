import { expect, type Page } from '@playwright/test'
import { loginAs, trackErrors, visitRoute } from './helpers'

export async function runCompanyRoleCheck(page: Page) {
  const tracker = trackErrors(page)

  await loginAs(page, 'company')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/courses')
  await expect(page.getByRole('heading', { name: 'Kursübersicht' })).toBeVisible()

  await visitRoute(page, '/client/finance')
  await expect(page.getByRole('heading', { name: 'Rechnungsbuch' })).toBeVisible()

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/, level: 2 })).toBeVisible()

  tracker.assertClean()
}
