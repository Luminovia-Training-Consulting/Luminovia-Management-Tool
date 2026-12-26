import { expect, type Page } from '@playwright/test'
import { loginAs, optionalEnv, trackErrors, visitRoute } from './helpers'

export async function runParticipantRoleCheck(page: Page) {
  const tracker = trackErrors(page)
  const courseId = optionalEnv('LV_LIVE_COURSE_ID')
  const assignmentId = optionalEnv('LV_LIVE_ASSIGNMENT_ID')

  await loginAs(page, 'participant')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/lms')
  await expect(page.getByRole('heading', { name: 'Mein Lernbereich' })).toBeVisible()

  if (courseId) {
    await visitRoute(page, `/lms?run=${encodeURIComponent(courseId)}`)
    await expect(page.getByRole('heading', { name: 'Mein Lernbereich' })).toBeVisible()
    await expect(page.locator('nav[aria-label="Lernbereich"]')).toBeVisible()
    await expect(page.getByText('Kein Zugriff')).toHaveCount(0)

    if (assignmentId) {
      await visitRoute(
        page,
        `/lms?run=${encodeURIComponent(courseId)}&assignment=${encodeURIComponent(assignmentId)}`,
      )
      await expect(page.getByRole('heading', { name: 'Mein Lernbereich' })).toBeVisible()
      await expect(page.locator('nav[aria-label="Lernbereich"]')).toBeVisible()
      await expect(page.getByText('Kein Zugriff')).toHaveCount(0)
    }
  }

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/, level: 2 })).toBeVisible()

  tracker.assertClean()
}
