import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { defaultDashboardPreferences } from '../shared/settings/personal-schema'
const job = '1dfa270d-07b9-4bdb-92d8-68d940d7272b'
const run = '90990f89-1b9a-4410-9822-3071f801e396'
const title = 'Industrie 4.0 und cyberphysische Systeme'
for (const company of [false, true])
  test(
    'dashboard role boundaries and ' + (company ? 'company counts' : 'confirmed teaching preparation'),
    async ({ page }, info) => {
      const errors: string[] = []
      const calls: string[] = []
      let version = 0
      let hidden = false
      page.on('pageerror', (err) => errors.push(err.message))
      const time = () => new Date().toISOString()
      const dates = { id: actor, starts_at: time(), ends_at: new Date(Date.now() + 3600000).toISOString() }
      await page.route('**/backend/**', (route) => {
        const path = new URL(route.request().url()).pathname.split('/').pop()!
        const reply = (json: unknown, status = 200) => route.fulfill({ status, json })
        calls.push(path)
        if (path === 'analytics_access')
          return reply({ personal: true, staff: true, time_zone: 'Europe/Berlin', organisations: [] })
        if (path === 'analytics_report') {
          const { p_from, p_scope } = route.request().postDataJSON()
          if (p_scope !== 'personal') errors.push('wrong report scope')
          const amount = {
            past_net: 200,
            future_net: 300,
            lecturer_cash: 500,
            customer_cash: null,
            past_gross: null,
            future_gross: null,
            missing_gross: null,
          }
          return reply({
            time_zone: 'Europe/Berlin',
            can_model_pipeline: false,
            months: [
              {
                month: p_from,
                history: true,
                forecast: true,
                past_assignments: 1,
                future_assignments: 1,
                past_minutes: 90,
                future_minutes: 210,
                open_positions: null,
                currencies: { EUR: amount, AUD: { ...amount, past_net: 0, future_net: 0, lecturer_cash: 0 } },
              },
            ],
          })
        }
        if (path === 'dashboard_preferences')
          return reply({
            ...defaultDashboardPreferences,
            hidden_widgets: hidden ? ['teaching_day', 'followups'] : [],
          })
        if (path === 'save_dashboard_preferences') {
          const body = route.request().postDataJSON()
          return reply({ ...body.p_payload, version: (body.p_expected_version ?? 0) + 1 })
        }
        if (path === 'session_directory' && route.request().postDataJSON().user === actor)
          return reply(company ? ['client'] : ['lecturer', 'management'])
        if (path === 'job_dashboard')
          return reply({
            open_count: 56,
            assignment_count: 23,
            next_session_count: 77,
            matching: false,
            suggestions: [],
            next_assignments: [
              { ...dates, job: { id: job, title }, accepted_fee: { total_amount: 2150, currency: 'EUR' } },
            ],
            management: { drafts: 7, expired: 2, upcoming: 5 },
            as_of: time(),
          })
        if (path === 'dashboard_next_course_preparation')
          return reply({ id: run, step: { code: 'instructions', responsible: 'lecturer' } })
        const preparation = {
          materials_ready: version > 0,
          location_ready: false,
          contact_ready: false,
          version,
        }
        if (path === 'teaching_day')
          return reply({
            day: time().slice(0, 10),
            time_zone: 'Europe/Berlin',
            sessions: [
              {
                ...dates,
                job_id: job,
                claim_id: actor,
                title,
                course_run_id: run,
                customer_name: 'Beispiel GmbH',
                location: 'https://meet.example.invalid/lesson',
                documents: [],
                delivery_type: 'online',
                time_zone: 'Europe/Berlin',
                preparation,
              },
            ],
          })
        if (path === 'save_teaching_preparation') {
          const args = route.request().postDataJSON()
          if (args.p_claim_id !== actor || args.p_expected_version !== version)
            errors.push('wrong claim or version')
          if (version) return reply({ code: '40001' }, 409)
          version++
          return reply({ ...preparation, materials_ready: true, version })
        }
        if (!company && (path === 'my_availability' || path === 'job_substitutions')) return reply([])
        if (company && path === 'calendar_course_runs')
          return reply({
            items: [
              {
                id: run,
                course_templates: { title: 'Unternehmensschulung' },
                course_sessions: [dates],
              },
            ],
            next_after: null,
          })
        if (company && path === 'global_calendar_events')
          return reply({ items: [], has_more: false, next_cursor: null })
        if (path === 'personal_calendar_window')
          return reply({
            items:
              route.request().postDataJSON().p_kind === 'personal'
                ? [{ ...dates, user_id: actor, title: 'Kursplanung abstimmen', description: 'Vorbereitung' }]
                : [],
            has_more: false,
          })
        errors.push(path)
        return reply(null)
      })
      await signIn(page, company ? [] : ['jobs.manage'], false, 'Übersicht', true)
      const summary = page.getByRole('region', { name: 'Kennzahlen' })
      await expect(summary).toContainText('77')
      await expect(summary).toContainText('23')
      await expect(page.getByText('Im Blick behalten')).toBeVisible()
      await expect(page.getByText(company ? 'Unternehmensschulung' : 'Kursplanung abstimmen')).toBeVisible()
      await expect(summary).toContainText(company ? 'Besetzte Aufträge' : 'Bestätigte Einsätze')
      const month = page.getByRole('button', { name: 'Mein Monat · Stunden und Honorare' })
      if (company) {
        expect(calls).not.toContain('analytics_access')
        await expect(month).toHaveCount(0)
        await expect(page.getByText('Unterricht heute')).toHaveCount(0)
        await expect(page.getByText('Kursplanung abstimmen')).toHaveCount(0)
        await expect(page.getByText(/netto pro Auftrag/)).toHaveCount(0)
        expect(calls).not.toContain('teaching_day')
        expect(calls).not.toContain('dashboard_next_course_preparation')
        expect(calls).not.toContain('my_availability')
        expect(calls).not.toContain('job_substitutions')
      } else {
        await expect(page.getByText(/netto pro Auftrag/)).toContainText('2.150,00')
        await expect(page.getByText('Nächster Schritt · Hinweise')).toHaveAttribute(
          'href',
          '/readiness?run=' + run,
        )
        await expect(page.getByText('Zum Meeting')).toHaveAttribute(
          'href',
          'https://meet.example.invalid/lesson',
        )
        await expect(month).toHaveAttribute('aria-expanded', 'true')
        await expect(page.getByText('500,00 €', { exact: true })).toBeVisible()
        await expect(page.getByText(/5 Stunden Unterricht/)).toBeVisible()
        await month.click()
        await expect(page.getByText(/5 Stunden Unterricht/)).toHaveCount(0)
        expect(calls.filter((s) => s === 'analytics_report')).toHaveLength(1)
        const box = page.getByRole('checkbox', { name: 'Material vorbereitet' })
        await box.click()
        await expect(box).toBeChecked()
        await page.getByRole('checkbox', { name: 'Kontakt geklärt' }).click()
        await expect(page.getByRole('alert')).toContainText('zwischenzeitlich')
        await expect(box).toBeDisabled()
        await page.getByRole('button', { name: 'Vorbereitung neu laden' }).click()
        await expect(box).toBeEnabled()
      }
      expect(calls.filter((s) => s === 'job_dashboard')).toHaveLength(1)
      expect(calls).not.toContain('my_assignment_fees')
      expect(calls).not.toContain('course_library')
      expect(errors).toEqual([])
      await expect(page.getByRole('search', { name: 'Portal-Suche' })).toBeVisible()
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
      await page.evaluate(() => window.scrollTo({ top: 0, behavior: 'instant' }))
      await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeInViewport()
      await expect(page.getByRole('link', { name: 'Zum Inhalt springen' })).not.toBeInViewport()
      await page.screenshot({ path: info.outputPath('overview.png'), fullPage: true })
      hidden = true
      const before = calls.filter((s) => s === 'teaching_day').length
      await page.getByRole('link', { name: 'Ansicht anpassen' }).click()
      await page.waitForURL(/\/settings/)
      await page.getByRole('tab', { name: 'Darstellung', exact: true }).click()
      await page.getByRole('button', { name: 'Übersicht speichern' }).click()
      await expect(page.getByText('Übersicht gespeichert.')).toBeVisible()
      await page.goBack()
      await expect(page.getByRole('region', { name: 'Kennzahlen' })).toContainText('77')
      await expect(page.getByText('Im Blick behalten')).toHaveCount(0)
      await expect(page.getByText('Unterricht heute')).toHaveCount(0)
      expect(calls.filter((s) => s === 'teaching_day')).toHaveLength(before)
      const searchbox = page.getByRole('searchbox', { name: 'Suchbegriff im Portal' })
      await searchbox.fill('Kursmaterial')
      await searchbox.press('Enter')
      await expect(page).toHaveURL(/\/search$/)
    },
  )
