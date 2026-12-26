import { test, expect } from '@playwright/test'
import { actor as id, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

test('own CV and explicit qualification consent', async ({ page }) => {
  const topic = '72965a78-2499-4edd-bddc-4c885caaa430'
  const version = 'ead69148-0954-4f82-aad7-25573970cee6'
  const review = {
    user_id: id,
    topic_id: topic,
    verified: false,
    valid_until: null,
    version: 3,
    evidence: null,
  }
  const proof = {
    id,
    version_id: version,
    document_id: topic,
    name: 'Fachnachweis.pdf',
    sha256: 'b'.repeat(64),
    version: 1,
    created_at: '2026-03-19T13:00:00Z',
  }
  const cv = {
    id: topic,
    kind: 'cv',
    owner_id: id,
    status: 'clean',
    scope: 'personal',
    current_version_id: version,
    original_name: 'Vita.pdf',
    created_at: proof.created_at,
    deleted_at: null,
  }
  let uploaded = false
  const changes: unknown[] = []
  const errors: string[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'profile_avatar':
        return reply(null)
      case 'own_profile_details':
        return reply({
          country: '',
          teaching_experience: '',
          languages: [],
          labels: [],
          teaching_minutes: 0,
        })
      case 'contact_visibility_preferences':
        return reply({
          email_visible: false,
          phone_visible: false,
          email_address: null,
          phone_number: null,
          can_share: true,
          version: 0,
        })
      case 'profile_topic_preferences':
        return reply({ visible: false, can_share: true, version: 0 })
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'analytics_report': {
        const amount = {
          past_net: 0,
          future_net: 0,
          past_gross: null,
          future_gross: null,
          missing_gross: null,
          lecturer_cash: 0,
          customer_cash: null,
        }
        return reply({
          time_zone: 'Europe/Berlin',
          can_model_pipeline: false,
          months: [
            {
              month: req.postDataJSON().p_from,
              history: false,
              forecast: true,
              past_assignments: 0,
              future_assignments: 0,
              past_minutes: 0,
              future_minutes: 0,
              open_positions: null,
              currencies: { EUR: amount, AUD: amount },
            },
          ],
        })
      }
      case 'session_directory': {
        const lookup = req.postDataJSON().p_lookup
        if (lookup === 'roles') return reply(['lecturer'])
        if (lookup === 'profile')
          return reply({
            id,
            active: true,
            display_name: 'Ada',
            luminovia_user_id: null,
            bio_de: null,
            bio_en: null,
            phone: null,
            time_zone: 'Europe/Berlin',
          })
        if (lookup === 'expertise')
          return reply([{ user_id: id, topic_id: topic, verified: false, valid_until: null }])
        if (lookup === 'topics')
          return reply([{ id: topic, label_de: 'Fachdidaktik', label_en: '', archived_at: null }])
        break
      }
      case 'document_index':
        return reply(uploaded && req.postDataJSON().kind === 'cv' ? [cv] : [])
      case 'files':
        uploaded = true
        return reply({ document: cv })
      case 'qualification_review':
        return reply(review)
      case 'own_qualification_certificates':
        return reply({ items: [proof], has_more: false, next_cursor: null })
      case 'save_qualification_evidence':
        changes.push(req.postDataJSON())
        return reply({ ...review, version: 4, evidence: proof })
    }
    errors.push('Unexpected request ' + path)
    return reply(null)
  })
  await signIn(page)
  await page.goto('/profile')
  await expect(page.getByLabel('Anzeigename')).toHaveValue('Ada')
  await page
    .getByLabel('Lebenslauf auswählen')
    .setInputFiles({ name: 'Vita.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.4') })
  expect(uploaded).toBe(false)
  await page.getByRole('button', { name: 'Hochladen', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Vita.pdf herunterladen' })).toBeVisible()
  await page.getByRole('button', { name: 'Nachweis', exact: true }).click()
  await selectUiOption(page, page.getByLabel('Zertifikatsversion'), 'Fachnachweis.pdf · Version 1')
  const save = page.getByRole('button', { name: 'Version freigeben' })
  await expect(save).toBeDisabled()
  await page.getByRole('checkbox', { name: /diese Version/ }).click()
  expect(changes).toHaveLength(0)
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await save.click()
  await expect(page.getByText('Zertifikat freigegeben.')).toBeVisible()
  expect(changes).toEqual([
    { p_topic_id: topic, p_expected_version: 3, p_version_id: version, p_request_id: expect.any(String) },
  ])
  expect(errors).toEqual([])
})
