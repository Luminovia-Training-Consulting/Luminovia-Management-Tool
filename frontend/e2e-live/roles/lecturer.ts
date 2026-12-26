import { expect, type Page } from '@playwright/test'
import { loginAs, trackErrors, visitRoute } from './helpers'

export async function runLecturerRoleCheck(page: Page) {
  const tracker = trackErrors(page)

  await loginAs(page, 'lecturer')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()
  const isDesktop = (page.viewportSize()?.width ?? 1440) >= 1024
  if (isDesktop) {
    await expect(page.locator('#desktop-navigation a[href="/admin"]')).toHaveCount(0)
  } else {
    await page.locator('#mobile-navigation-trigger').click()
    const mobileNav = page.getByRole('dialog')
    await expect(mobileNav).toBeVisible()
    await expect(mobileNav.locator('a[href="/admin"]')).toHaveCount(0)
    await page.keyboard.press('Escape')
    await expect(mobileNav).toBeHidden()
  }

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/finance')
  await expect(page.getByRole('heading', { name: 'Meine Rechnungen' })).toBeVisible()

  await visitRoute(page, '/finance?invoice=new')
  await expect(page.getByRole('heading', { name: 'Rechnung einreichen' })).toBeVisible()

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/, level: 2 })).toBeVisible()
  const helpNav = page.locator('nav[aria-label="Hilfethemen"]')
  await expect(helpNav.getByRole('link', { name: 'Dashboard' })).toBeVisible()
  await expect(helpNav.locator('a[href*="topic=admin"]')).toHaveCount(0)

  await visitRoute(page, '/help?topic=admin')
  await expect(page.getByText(/Diese Anleitung gibt es nicht/)).toBeVisible()

  tracker.assertClean()
}
