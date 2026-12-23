import { test, expect } from '@playwright/test'
import { signIn } from './isolated-login'
test('enquiries expose a scoped detail and replay only an unchanged note after a lost response', async ({
  page,
}) => {
  const id = 'c199d208-bb73-4e31-bb11-0e1666f90da9'
  const at = '2027-01-02T09:00:00Z'
  let version = 2
  const submitted: string[] = []
  const payload = {
    company_name: 'Test GmbH',
    contact_name: 'Test',
    email: 'test@example.invalid',
    phone: '',
    topic: 'Vue Schulung',
    message: 'Anfrage',
    preferred_dates: '',
    duration: '',
    delivery_type: 'flexible',
    time_zone: 'Europe/Berlin',
    locale: 'de',
    privacy_notice_version: '1',
    consent: true,
  }
  await page.route('**/rpc/enquiry_*', (route) => {
    const detail = { id, status: 'reviewing', version, received_at: at, updated_at: at }
    if (route.request().url().endsWith('enquiry_context'))
      return route.fulfill({ json: { staff: [], organisations: [], templates: [], can_convert: true } })
    if (route.request().url().endsWith('enquiry_detail'))
      return route.fulfill({
        json: {
          ...detail,
          history: [],
          organisation_id: id,
          responsible_id: null,
          course_run_id: null,
          payload,
        },
      })
    return route.fulfill({
      json: {
        items: [
          { ...detail, topic: payload.topic, company_name: payload.company_name, responsible_name: null },
        ],
        has_more: false,
        next_cursor: null,
      },
    })
  })
  await page.route('**/rpc/manage_enquiry', (route) => {
    const body = route.request().postDataJSON()
    submitted.push(body.p_request_id)
    expect(body).toMatchObject({
      p_enquiry_id: id,
      p_action: 'note',
      p_expected_version: 2,
      p_payload: { note: 'Freigabe prüfen' },
    })
    if (submitted.length === 1) return route.fulfill({ status: 503, json: { code: 'PT503' } })
    version++
    return route.fulfill({ json: id })
  })
  await signIn(page, ['organisations.manage'])
  // Kundenanfragen has no sidebar entry; it is reached from /admin and by direct link.
  await page.goto('/enquiries')
  await expect(page.getByRole('heading', { level: 1, name: 'Kundenanfragen' })).toBeVisible()
  await page.getByRole('link', { name: /Vue Schulung/ }).click()
  await expect(page.getByText('test@example.invalid', { exact: false })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Kursentwurf erstellen' })).toHaveCount(0)
  await page.getByRole('button', { name: 'Notiz ergänzen' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Interne Notiz').fill('Freigabe prüfen')
  await dialog.getByRole('button', { name: 'Notiz ergänzen' }).click()
  await expect(dialog.getByLabel('Interne Notiz')).toBeDisabled()
  await dialog.getByRole('button', { name: 'Erneut versuchen' }).click()
  await expect(page.getByText('Änderung bestätigt.')).toBeVisible()
  expect(submitted).toHaveLength(2)
  expect(submitted[0]).toBeTruthy()
  expect(submitted[1]).toBe(submitted[0])
})
