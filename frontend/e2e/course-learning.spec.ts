import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

test('course directory, scoped roster correction, log signature and readiness links', async ({ page }) => {
  page.setDefaultTimeout(10000)
  const id = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
  const person = 'eafc64db-de0d-44cc-af22-1318245cf84d'
  const time_zone = 'Europe/Berlin'
  const slot = { id: actor, starts_at: '2024-06-07T08:00:00Z', ends_at: '2024-06-07T10:00:00Z' }
  const title = 'Kursbeispiel'
  const lesson = {
    lecturer_name: 'Alex Beispiel',
    scheduled_start: slot.starts_at,
    scheduled_end: slot.ends_at,
    time_zone,
  }
  const unexpected: string[] = []
  let corrected = false
  let published = false
  let draft: unknown = null
  const content = {
    modules: [
      {
        id: person,
        title: 'Grundlagen',
        description: 'Kapitel 1',
        lessons: [
          {
            id: actor,
            title: 'Einstieg',
            objectives: 'Grundlagen kennenlernen',
            duration_minutes: 15,
            body: {
              type: 'doc',
              content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Lektionstext' }] }],
            },
          },
        ],
      },
    ],
  }
  const studio = () => ({
    can_edit: true,
    published_version: 1,
    published_content: content,
    published_at: slot.ends_at,
    draft_version: draft ? 1 : 0,
    draft_base_version: 1,
    draft_content: draft,
    versions: [{ version: 1, published_at: slot.ends_at, module_count: 1 }],
  })
  let signed: unknown = null
  page.on('pageerror', (err) => unexpected.push(err.message))
  await page.route('**/backend/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'session_directory':
        return reply(
          req.postDataJSON()?.p_lookup === 'roles'
            ? ['admin', 'lecturer']
            : { id: actor, display_name: 'Test' },
        )
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'calendar_course_runs':
        return reply({ items: [], next_after: null })
      case 'global_calendar_events':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'commission_access':
        return reply({ can_manage_gross: false })
      case 'installation_capabilities':
        return reply({ edition: 'internal', lms_available: true })
      case 'my_course_workspaces':
        return reply({
          items: [
            {
              ...slot,
              id,
              title,
              time_zone,
              lms_enabled: true,
              organisation_name: null,
              instructor_names: [lesson.lecturer_name],
              session_count: 1,
              elapsed_session_count: 1,
            },
          ],
          next_cursor: null,
        })
      case 'course_workspace':
        return reply({
          id,
          title,
          time_zone,
          lms_enabled: true,
          access: {
            lms_enabled: true,
            manager: false,
            staff: true,
            teacher: true,
            client: false,
            learner: false,
          },
          sessions: [{ ...slot, can_check_in: false }],
          resources: [],
        })
      case 'course_content_studio':
        return reply(studio())
      case 'course_content_action': {
        const change = req.postDataJSON()
        expect(change).toMatchObject({
          p_run_id: id,
          p_action: 'save_draft',
          p_payload: { published_version: 1, draft_version: 0 },
        })
        expect(change.p_payload.content.modules[0].title).toBe('Entwurf')
        expect(change.p_payload.content.modules[0].lessons).toEqual(content.modules[0]?.lessons)
        draft = change.p_payload.content
        return reply(studio())
      }
      case 'course_gradebook':
        expect(req.postDataJSON()).toEqual({ p_run_id: id, p_offset: 0, p_limit: 20 })
        return reply({
          can_manage: true,
          policy: { version: 1, scheme: 'percentage', bands: [], created_at: slot.starts_at },
          learners: [
            {
              user_id: person,
              name: 'Kim Beispiel',
              status: 'completed',
              best_attempt: {
                id: actor,
                quiz_version: 3,
                score: 75,
                passed: true,
                created_at: slot.starts_at,
              },
              preview: { grade_percent: 75, grade_label: null },
              grade: published
                ? {
                    revision: 1,
                    attempt_id: actor,
                    quiz_version: 3,
                    score: 75,
                    passed: true,
                    policy_version: 1,
                    grade_percent: 75,
                    grade_label: null,
                    corrected: false,
                    published_at: slot.ends_at,
                  }
                : null,
            },
          ],
          own_grade: null,
          total: 1,
          offset: 0,
          limit: 20,
        })
      case 'course_workspace_action':
        expect(req.postDataJSON()).toEqual({
          p_run_id: id,
          p_expected_version: 1,
          p_action: 'gradebook_publish',
          p_payload: { user_id: person, attempt_id: actor, expected_revision: 0, reason: '' },
        })
        published = true
        return reply({ revision: 1 })
      case 'course_session_register':
        expect(req.postDataJSON()).toEqual({ p_run_id: id, p_session_id: actor })
        return reply({
          session_id: actor,
          starts_at: slot.starts_at,
          ends_at: slot.ends_at,
          time_zone,
          evidence: [],
          history: [],
          rows: [
            {
              user_id: person,
              name: 'Kim Beispiel',
              version: corrected ? 3 : 2,
              status: corrected ? 'excused' : 'absent',
              arrival_at: null,
              departure_at: null,
              note: '',
            },
          ],
        })
      case 'save_course_session_attendance':
        expect(req.postDataJSON()).toMatchObject({
          p_run_id: id,
          p_session_id: actor,
          p_user_id: person,
          p_status: 'excused',
          p_expected_version: 2,
          p_reason: 'Entschuldigung erhalten',
        })
        corrected = true
        return reply({ status: 'excused', minutes: 0, version: 3 })
      case 'course_lesson_log_detail':
        return reply({
          ...lesson,
          course_run_id: id,
          session_id: actor,
          title,
          can_sign: true,
          expected_revision: signed ? 1 : 0,
          signed,
          history: [],
        })
      case 'sign_course_lesson_log':
        expect(req.postDataJSON()).toMatchObject({
          p_session_id: actor,
          p_expected_revision: 0,
          p_topic: 'Einführung',
          p_description: 'Grundlagen',
          p_expected_start: slot.starts_at,
          p_expected_end: slot.ends_at,
        })
        signed = {
          ...lesson,
          revision: 1,
          topic: 'Einführung',
          description: 'Grundlagen',
          signed_at: slot.ends_at,
        }
        return reply(signed)
      case 'course_readiness_overview':
        return reply([
          {
            ...slot,
            id,
            title,
            time_zone,
            organisation_name: null,
            as_of: slot.ends_at,
            status: 'ready',
            percentage: 100,
            completed_count: 1,
            applicable_count: 1,
            preparation_deadline: null,
            is_mine: true,
            checks: [],
          },
        ])
      case 'course_readiness':
        return reply([
          {
            ...slot,
            id,
            title,
            time_zone,
            organisation_name: null,
            as_of: slot.ends_at,
            status: 'ready',
            percentage: 100,
            completed_count: 1,
            applicable_count: 1,
            checks: [],
            delivery_type: 'online',
            venue: '',
            meeting_url: 'javascript:alert(1)',
            can_manage: false,
            can_acknowledge: false,
            settings: {
              version: 0,
              materials_required: false,
              customer_required: false,
              contact_required: false,
              agreement_required: false,
              instructions_required: true,
              instructions: 'Bitte vorab prüfen',
              instruction_version: 1,
              meeting_url: '',
              preparation_deadline: null,
              sessions_confirmed: true,
            },
            tasks: [],
            lecturers: [],
            responsible_people: [],
            documents: [],
            jobs: [],
          },
        ])
      case 'reviewable_courses':
        return reply([
          {
            course_run_id: id,
            title,
            lecturer_id: person,
            lecturer_name: lesson.lecturer_name,
            ends_at: slot.ends_at,
            review: null,
          },
        ])
      default:
        unexpected.push(String(path))
        return reply(null)
    }
  })
  await signIn(page, undefined, true)
  const click = (name: string) => page.getByRole('button', { name, exact: true }).click()
  await page.goto('/lms')
  await page.getByRole('link', { name: 'Unterricht', exact: true }).click()
  await selectUiOption(
    page,
    page.getByRole('combobox', { name: 'Termin', exact: true }),
    /07\.06\.2024.*10:00.*12:00/,
  )
  await click('Korrigieren')
  await selectUiOption(page, page.getByRole('combobox', { name: 'Status', exact: true }), 'Entschuldigt')
  await page.getByLabel('Korrekturgrund').fill('Entschuldigung erhalten')
  await click('Anwesenheit speichern')
  await expect(page.getByRole('group').filter({ hasText: 'Kim Beispiel' })).toContainText('Entschuldigt')
  await click('Lehrplan öffnen')
  await page.getByText('Lehrplan bearbeiten', { exact: true }).click()
  await page.getByLabel('Modultitel').fill('Entwurf')
  await click('Entwurf speichern')
  await expect(page.getByText('Änderung gespeichert.', { exact: true })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Grundlagen', exact: true })).toBeVisible()
  await click('Bewertungen öffnen')
  await click('75 % veröffentlichen')
  expect(published).toBe(false)
  await click('Verbindlich veröffentlichen')
  await expect(page.getByText(/Veröffentlicht · 75/)).toBeVisible()
  await page.goto('/delivery?log=' + actor)
  await page.getByLabel('Thema', { exact: true }).fill('Einführung')
  await page.getByLabel('Unterrichtsinhalt').fill('Grundlagen')
  await click('Eintrag prüfen')
  expect(signed).toBeNull()
  await click('Jetzt signieren')
  await expect(page.getByText(/Signiert von Alex/)).toBeVisible()
  await page.goto('/readiness')
  await page.getByRole('link', { name: /Kursbeispiel/ }).click()
  await expect(page.getByText('Bitte vorab prüfen')).toBeVisible()
  await expect(page.getByRole('link', { name: 'Online-Zugang öffnen' })).toHaveCount(0)
  await page.goto('/my-reviews')
  await expect(page.getByRole('heading', { name: title })).toBeVisible()
  expect(unexpected).toEqual([])
})
