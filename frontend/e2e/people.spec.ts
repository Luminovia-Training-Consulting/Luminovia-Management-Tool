import { expect, test } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

const id = '72965a78-2499-4edd-bddc-4c885caaa430'
const person = {
  id,
  display_name: 'Testlehrkraft',
  luminovia_user_id: null,
  bio_de: null,
  bio_en: null,
  country: 'DE',
}
const account = {
  ...person,
  email: 'target@example.invalid',
  active: true,
  can_change_active: true,
  can_assign_roles: true,
  can_resend_setup: true,
  roles: ['lecturer'],
}
const permissions = ['users.manage', 'users.roles.manage', 'contracts.read', 'qualifications.verify']
for (const role of ['management', 'client']) {
  test('people access – ' + role, async ({ page }) => {
    const requests: string[] = []
    const unexpected: string[] = []
    page.on('pageerror', (error) => unexpected.push(error.message))
    await page.route('**/backend/**', (route) => {
      const request = route.request()
      const path = new URL(request.url()).pathname.split('/').pop()!
      requests.push(path)
      const reply = (json: unknown) => route.fulfill({ json })
      switch (path) {
        case 'personal_calendar_window':
          return reply({ items: [], has_more: false, next_cursor: null })
        case 'access':
          return reply({ can_admin: false, kinds: role === 'management' ? ['account'] : [] })
        case 'session_directory':
          if (request.postDataJSON().p_lookup === 'roles') return reply([role])
          if (request.postDataJSON().p_lookup === 'expertise')
            return reply([{ user_id: id, topic_id: actor, verified: false, valid_until: null }])
          if (request.postDataJSON().p_lookup === 'topics')
            return reply([{ id: actor, label_de: 'Didaktik', label_en: '', archived_at: null }])
          break
        case 'qualification_review':
          return reply({
            user_id: id,
            topic_id: actor,
            version: 3,
            verified: false,
            valid_until: null,
            evidence: null,
          })
        case 'company_lecturer_feedback':
          return request.postDataJSON().p_user_id
            ? reply({
                lecturer: { ...person, teaching_minutes: 45 },
                reviews: [{ id, score: 4, rater_role: 'learner' }],
                qualifications: [],
                next: null,
              })
            : reply({ lecturers: [person], next: null })
        case 'people_directory':
          return reply([
            { ...person, readiness: { setup: false, booking: 'setup', confirmed_after_invite: false } },
          ])
        case 'person_profile':
          return reply({
            ...person,
            languages: ['Deutsch'],
            topics: [],
            teaching_experience: 'Didaktik',
            teaching_minutes: 45,
            cv: { id, current_version_id: actor, name: 'CV.pdf' },
          })
        case 'users':
          return reply({ items: [account], offset: 0, limit: 25, total: 1 })
        case 'roles':
          if (request.method() === 'GET')
            return reply([
              { role: 'lecturer', assignable: true },
              { role: 'participant', assignable: true },
              { role: 'admin', assignable: false },
            ])
          break
        case 'commercial_people':
          return reply([{ id }])
        case 'document_index':
          return reply([])
      }
      unexpected.push(path)
      return reply(null)
    })
    await signIn(page, role === 'management' ? permissions : [])
    await page.goto('/people')
    const setup = page.getByRole('button', { name: 'Kontoeinrichtung prüfen' })
    const resend = page.getByRole('button', {
      name: /Einrichtungslink erneut senden|Bestätigungsmail erneut senden/,
    })
    if (role === 'client') {
      await page.getByRole('button', { name: 'Testlehrkraft' }).click()
      await expect(page.getByText('4 / 5')).toBeVisible()
      expect(requests).not.toContain('people_directory')
      await page.goto('/people?lecturers=booked')
      await page.getByRole('button', { name: 'Profil ansehen' }).click()
      await expect(page.getByRole('button', { name: 'Lebenslauf herunterladen' })).toBeVisible()
      await expect(setup).toHaveCount(0)
      await expect(resend).toHaveCount(0)
      expect(requests).not.toContain('users')
      expect(requests).not.toContain('document_index')
    } else {
      await expect(resend).toBeVisible()
      await setup.click()
      await expect(page.getByText('Einrichtung offen', { exact: true })).toBeVisible()
      await page.getByRole('button', { name: 'Dokumente prüfen' }).click()
      await expect(page.getByLabel('Lebenslauf auswählen')).toBeVisible()
      await expect(page.getByLabel('Zertifikate auswählen')).toBeVisible()
      await selectUiOption(page, page.getByLabel('Qualifikation prüfen'), 'Didaktik')
      await expect(page.getByText('Kein Beleg freigegeben.')).toBeVisible()
      expect(requests.filter((path) => path === 'document_index')).toHaveLength(2)
      await page.getByRole('button', { name: 'Konto deaktivieren' }).click()
      await page.getByRole('button', { name: 'Abbrechen' }).click()
      await expect(resend).toBeVisible()
      expect(requests).not.toContain('set_user_active')
      await page.goto('/admin/accounts')
      await page.getByRole('button', { name: 'Rollen bearbeiten' }).click()
      await page.getByRole('button', { name: 'Teilnehmer', exact: true }).click()
      await page.getByRole('button', { name: 'Rollen prüfen' }).click()
      await expect(page.getByText('Testlehrkraft · Dozent, Teilnehmer')).toBeVisible()
      await page.getByRole('button', { name: 'Abbrechen' }).click()
      await page.getByRole('button', { name: 'Konto einladen' }).click()
      await page.getByLabel('E-Mail-Adresse').fill('test@example.invalid')
      await selectUiOption(page, page.getByRole('combobox', { name: /Rolle/ }), 'Dozent')
      await page.getByRole('button', { name: 'Einladung prüfen' }).click()
      await expect(page.getByRole('button', { name: 'Einladung senden' })).toBeVisible()
      await page.getByRole('button', { name: 'Abbrechen' }).click()
      expect(requests).not.toContain('invitations')
    }
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
    expect(unexpected).toEqual([])
  })
}
