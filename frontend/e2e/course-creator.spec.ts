import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

test('enquiry-linked course draft pins the company across save, close and resume', async ({ page }) => {
  page.setDefaultTimeout(10000)
  const org = '6afdc9ab-8c31-47c6-8246-74ae2447e84a'
  const company = {
    id: org,
    name: 'Test GmbH',
    archived_at: null,
    time_zone: 'Europe/Berlin',
    country: null,
    city: null,
    industry: null,
    tags: [],
  }
  let draft = {
    id: actor,
    title: 'Kursplanung',
    from_enquiry: true,
    revision: 1,
    updated_at: '2025-01-03T11:00:00Z',
    state: 'editing',
    course_run_id: null,
    next_action: null,
    payload: {
      run: {
        organisation_id: org,
        template_id: '',
        venue: '',
        delivery_type: 'online',
        archived: false,
        time_zone: 'Europe/Berlin',
        sessions: [{ starts_at: '', ends_at: '' }],
      },
      content: {
        title: 'Kursplanung',
        description: 'Kapitel 1',
        prerequisites: '',
        syllabus: '',
        archived: false,
        topic_ids: [],
      },
    },
  }
  const writes: string[] = []
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'global_calendar_events':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'calendar_course_runs':
        return reply({ items: [], next_after: null })
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'course_library': {
        const args = req.postData() ? req.postDataJSON() : null
        if (args?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        return reply([])
      }
      case 'course_card_readiness':
        return reply([])
      case 'organisation_directory':
        return reply([company])
      case 'training_operational_presets':
        expect(req.postDataJSON()).toEqual({ p_organisation_id: org })
        return reply([
          {
            id: actor,
            revision: 3,
            name: 'Werktags',
            archived_at: null,
            config: {
              time_zone: 'Europe/London',
              starts_at: null,
              ends_at: null,
              contact_id: null,
              delivery: null,
            },
          },
        ])
      case 'course_creator_drafts':
        if (req.postDataJSON().p_draft_id && req.postDataJSON().p_draft_id !== actor) return reply([])
        return reply([req.postDataJSON().p_draft_id ? draft : { ...draft, payload: null }])
      case 'course_creator_draft_action': {
        const body = req.postDataJSON()
        if (body.p_draft_id !== actor) {
          expect(body).toMatchObject({
            p_action: 'save',
            p_expected_revision: 0,
            p_payload: {
              run: { sessions: [{ starts_at: '2032-04-04T09:00', ends_at: '2032-04-04T17:00' }] },
            },
          })
          return reply({
            ...draft,
            id: body.p_draft_id,
            revision: 1,
            from_enquiry: false,
            payload: body.p_payload,
          })
        }
        writes.push(body.p_action)
        expect(body).toMatchObject({
          p_action: 'save',
          p_draft_id: actor,
          p_expected_revision: 1,
          p_payload: { content: { title: 'Inhouse' }, run: { organisation_id: org } },
        })
        draft = { ...draft, title: body.p_payload.content.title, payload: body.p_payload, revision: 2 }
        return reply(draft)
      }
      default:
        return route.fulfill({ status: 403, json: { code: '42501' } })
    }
  })
  await signIn(page)
  await page.goto('/courses?creator=' + actor)
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByRole('combobox', { name: 'Organisation', exact: true })).toBeDisabled()
  await dialog.getByLabel('Kurstitel').fill('Inhouse')
  await dialog.getByRole('button', { name: 'Entwurf speichern' }).click()
  await expect(dialog.getByText('Entwurf gespeichert', { exact: true })).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await page.getByRole('button', { name: 'Kursentwürfe' }).click()
  await expect(dialog.getByRole('button', { name: 'Duplizieren' })).toHaveCount(0)
  await dialog.getByRole('button', { name: 'Fortsetzen' }).click()
  await expect(dialog.getByLabel('Kurstitel')).toHaveValue('Inhouse')
  expect(writes).toEqual(['save'])
  await dialog.getByRole('button', { name: 'Weiter' }).click()
  await dialog.getByRole('button', { name: 'Firmenvorgaben' }).click()
  await selectUiOption(page, dialog.getByRole('combobox', { name: 'Firmenvorgabe' }), 'Werktags')
  await expect(dialog.getByLabel('Zeitzone', { exact: true })).toHaveValue('Europe/Berlin')
  await dialog.getByRole('checkbox', { name: /Zeitzone ändern/ }).click()
  await dialog.getByRole('button', { name: 'Vorgaben übernehmen' }).click()
  await expect(dialog.getByText('Übernommen · Werktags · Version 3')).toBeVisible()
  await expect(dialog.getByLabel('Zeitzone', { exact: true })).toHaveValue('Europe/London')
  await dialog.getByRole('button', { name: 'Verknüpfung lösen' }).click()
  await page.goto('/calendar?day=2032-04-04&scope=courses')
  await page.getByRole('link', { name: 'Kurs planen' }).click()
  await dialog.getByLabel('Kurstitel').fill('Neuer Kurs')
  await dialog.getByRole('button', { name: 'Weiter' }).click()
  await expect(dialog.getByLabel('Beginn')).toHaveValue('2032-04-04T09:00')
  await expect(dialog.getByLabel('Ende')).toHaveValue('2032-04-04T17:00')
})
