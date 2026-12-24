import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

test('calendar options separate publication, invitations, scoped feeds and a reviewed ICS import', async ({
  page,
}) => {
  let saved = false,
    published = false,
    invited = false,
    imported = false,
    feed = false
  const stamp = '2032-04-04T10:00:00Z'
  const event = {
    id: actor,
    title: 'Frühjahr',
    description: 'Veranstaltung',
    starts_at: stamp,
    ends_at: '2032-04-04T12:00:00Z',
    link_url: '',
    time_zone: 'UTC',
    archived_at: null,
    updated_at: stamp,
  }
  const recipient = { user_code: 'LV-1234-ABCD-EF01-2345-6789', name: 'Kim Beispiel', revision: 0 }
  const errors: string[] = []
  let firstRequest: string | undefined
  let accepted = false
  page.on('pageerror', (err) => errors.push(err.message))
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'global_calendar_events':
        return reply({
          items:
            saved && (req.postDataJSON().p_manage || published)
              ? [{ ...event, published, version: published ? 2 : 1 }]
              : [],
          has_more: false,
          next_cursor: null,
        })
      case 'calendar_course_runs':
        return reply({ items: [], next_after: null })
      case 'manage_global_event': {
        const args = req.postDataJSON()
        if (args.p_action === 'save') {
          if (!firstRequest) {
            firstRequest = args.p_request_id
            return route.fulfill({ status: 503, json: { code: 'temporary' } })
          }
          expect(args.p_request_id).toBe(firstRequest)
          expect(args).toMatchObject({ p_id: null, p_expected_version: 0, p_payload: { title: event.title } })
          saved = true
        } else {
          expect(args).toMatchObject({ p_id: actor, p_expected_version: 1, p_action: 'publish' })
          published = true
        }
        return reply({ ...event, published, version: published ? 2 : 1 })
      }
      case 'calendar_invitations':
        if (!req.postDataJSON().p_event_version) {
          expect(req.postDataJSON()).toEqual({ p_event_id: actor })
          return reply({
            items: [
              {
                event_id: actor,
                event_version: 2,
                revision: accepted ? 2 : 1,
                title: event.title,
                starts_at: stamp,
                ends_at: event.ends_at,
                time_zone: 'UTC',
                response: accepted ? 'accepted' : 'pending',
              },
            ],
            next_cursor: null,
          })
        }
        return reply(invited ? [{ ...recipient, revision: 1, withdrawn: false, response: 'pending' }] : [])
      case 'calendar_invitation_recipients':
        return reply([recipient])
      case 'set_calendar_invitation':
        expect(req.postDataJSON()).toEqual({
          p_event_id: actor,
          p_event_version: 2,
          p_user_code: recipient.user_code,
          p_invited: true,
          p_expected_revision: 0,
        })
        invited = true
        return reply(true)
      case 'my_calendar_subscriptions':
        return reply([])
      case 'reply_calendar_invitation':
        expect(req.postDataJSON()).toEqual({
          p_event_id: actor,
          p_event_version: 2,
          p_expected_revision: 1,
          p_response: 'accepted',
        })
        accepted = true
        return reply(true)
      case 'save_calendar_subscription':
        expect(req.postDataJSON()).toMatchObject({
          p_expected_version: 0,
          p_id: null,
          p_include_private: false,
          p_label: 'Testkalender',
        })
        feed = true
        return reply({
          id: actor,
          label: 'Testkalender',
          version: 1,
          revoked_at: null,
          created_at: stamp,
          expires_at: '2033-01-01T10:00:00Z',
          include_private: false,
        })
      case 'import_my_calendar':
        expect(req.postDataJSON().p_events).toMatchObject([
          { title: 'April', starts_at: '2032-04-04T10:00:00.000Z' },
        ])
        imported = true
        return reply({ created: 1, skipped: 0 })
      default:
        return route.fulfill({ status: 403, json: { code: '42501' } })
    }
  })
  await signIn(page)
  await page.goto('/calendar?day=2032-04-04')
  const click = (name: string) => page.getByRole('button', { name, exact: true }).click()
  const close = async () => {
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog')).toHaveCount(0)
  }
  await click('Kalenderoptionen')
  await selectUiOption(page, page.getByRole('combobox', { name: 'Anzeigezeitzone' }), 'UTC')
  await click('Veranstaltungen verwalten')
  await click('Veranstaltung anlegen')
  await page.getByLabel('Titel').fill(event.title)
  await click('Veranstaltung speichern')
  await click('Unverändert erneut senden')
  await click('Veröffentlichen')
  await click('Veröffentlichen')
  await click('Einladungen verwalten')
  await page.getByLabel('Name oder Benutzercode').fill('Kim')
  await click('Person suchen')
  await click('Einladen')
  await expect(page.getByText('Einladung gespeichert.')).toBeVisible()
  await close()
  await click('Kalenderoptionen')
  await click('Kalenderabos')
  await click('Neues Kalenderabo')
  await page.getByLabel('Bezeichnung').fill('Testkalender')
  await click('Abo erstellen')
  await expect(page.getByLabel('Abo-Adresse')).toBeVisible()
  await close()
  await click('Kalenderoptionen')
  await click('Import und Export')
  const ics = [
    'BEGIN:VCALENDAR',
    'VERSION:2.0',
    'BEGIN:VEVENT',
    'UID:april',
    'SUMMARY:April',
    'DTSTART:20320404T100000Z',
    'DTEND:20320404T120000Z',
    'END:VEVENT',
    'END:VCALENDAR',
    '',
  ].join('\r\n')
  await page
    .getByLabel('ICS oder JSON auswählen')
    .setInputFiles({ name: 'april.ics', mimeType: 'text/calendar', buffer: Buffer.from(ics) })
  await expect(page.getByText('Vorschau · 1 von 1 Termin ausgewählt')).toBeVisible({ timeout: 10000 })
  expect(imported).toBe(false)
  await click('Ausgewählte Termine importieren (1)')
  await expect(page.getByText('1 angelegt · 0 übersprungen')).toBeVisible()
  expect([saved, published, invited, feed, imported]).toEqual([true, true, true, true, true])
  await page.goto('/calendar?invitation=' + actor)
  await click('Zusagen')
  await expect(page.getByRole('article').getByText('Zugesagt', { exact: true })).toBeVisible()
  expect(errors).toEqual([])
})
