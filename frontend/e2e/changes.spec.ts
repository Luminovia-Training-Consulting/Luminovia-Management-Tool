import { test, expect } from '@playwright/test'
import { signIn } from './isolated-login'
import { id, summary, change, candidate } from '../tests/fixtures/amendments'
test('a change needs explicit approval, pins version and rechecks the case on conflict', async ({ page }) => {
  let calls = 0
  let decisions = 0
  await page.route('**/rpc/assignment_change_cases_page', (route) =>
    route.fulfill({ json: { items: [summary], next_cursor: null } }),
  )
  await page.route('**/rpc/assignment_changes', (route) => {
    calls++
    return route.fulfill({
      json: [calls === 1 ? change : { ...change, version: 4, status: 'withdrawn', can_respond: false }],
    })
  })
  await page.route('**/rpc/assignment_change_action', (route) => {
    const body = route.request().postDataJSON()
    expect(body).toMatchObject({ p_id: id, p_expected_version: 3, p_action: 'accept', p_note: '' })
    expect(body.p_request_id).toBeTruthy()
    decisions++
    return route.fulfill({ status: 409, json: { code: '40001', message: 'do not expose' } })
  })
  await signIn(page, ['jobs.manage'])
  // Auftragsänderungen has no sidebar entry; it is reached from the order pages and by direct link.
  await page.goto('/changes')
  await expect(page.getByRole('heading', { level: 1, name: 'Auftragsänderungen' })).toBeVisible()
  await page.getByRole('link', { name: /Temporärer Testkurs/ }).click()
  await expect(page.getByText('Erweitertes Angebot')).toBeVisible()
  await page.getByRole('button', { name: 'Zustimmen' }).click()
  const drawer = page.getByRole('dialog')
  const submit = drawer.getByRole('button', { name: 'Zustimmen' })
  await expect(submit).toBeDisabled()
  await drawer.getByRole('checkbox').click()
  await submit.click()
  await expect(drawer.getByRole('alert')).toContainText('Stand hat sich geändert')
  await expect(submit).toBeDisabled()
  await drawer.getByRole('button', { name: 'Aktuellen Stand laden' }).click()
  await expect(page.getByText('Zurückgezogen', { exact: true })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Zustimmen' })).toHaveCount(0)
  expect(decisions).toBe(1)
})
test('creates an amendment draft without silently submitting it', async ({ page }) => {
  await page.route('**/rpc/assignment_change_cases_page', (route) =>
    route.fulfill({ json: { items: [], next_cursor: null } }),
  )
  await page.route('**/rpc/changeable_assignments', (route) => route.fulfill({ json: [candidate] }))
  await page.route('**/rpc/save_assignment_change', (route) => {
    const body = route.request().postDataJSON()
    expect(body).toMatchObject({
      p_id: null,
      p_expected_version: 0,
      p_claim_id: candidate.claim_id,
      p_payload: { reason: 'Terminabstimmung', changes: { sessions: candidate.current.sessions } },
    })
    return route.fulfill({ json: id })
  })
  await page.route('**/rpc/assignment_changes', (route) =>
    route.fulfill({ json: [{ ...change, status: 'draft', can_submit: true, can_respond: false }] }),
  )
  await signIn(page, ['jobs.manage'])
  // Auftragsänderungen has no sidebar entry; it is reached from the order pages and by direct link.
  await page.goto('/changes')
  await expect(page.getByRole('heading', { level: 1, name: 'Auftragsänderungen' })).toBeVisible()
  await page.getByRole('button', { name: 'Änderung vorbereiten' }).click()
  await page.getByRole('button', { name: 'Auswählen' }).click()
  await page.getByRole('dialog').getByLabel('Begründung').fill('Terminabstimmung')
  await page.getByRole('button', { name: 'Entwurf speichern' }).click()
  await expect(page.getByRole('button', { name: 'Einreichen' })).toBeVisible()
  await expect(page).toHaveURL(new RegExp('/changes/' + id + '$'))
})
