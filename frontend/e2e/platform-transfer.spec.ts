import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'

test('review current JSON, export editable values and safely retry a lost response', async ({ page }) => {
  const requests: { id: string; apply: boolean }[] = []
  const failures: string[] = []
  page.on('pageerror', (error) => failures.push(error.message))
  const id = 'f521b9f1-72e5-4efe-8189-39473e42c266'
  const profile = {
    id: actor,
    active: true,
    display_name: 'Admin',
    luminovia_user_id: null,
    bio_de: null,
    bio_en: null,
    phone: null,
    time_zone: 'Europe/Berlin',
  }
  let lost = 4
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    if (path === 'session_directory')
      return reply(req.postDataJSON().p_lookup === 'roles' ? ['admin'] : profile)
    if (path === 'platform_json_targets')
      return reply({ items: [{ id, label: 'Testvorlage' }], next_cursor: null })
    if (path === 'platform_json_plan') {
      const { p_request_id, p_apply, p_document } = req.postDataJSON()
      const op = p_document.operations[0]
      expect(op.kind).toBe('course_template')
      expect(op.id).toBe(id)
      requests.push({ id: p_request_id, apply: p_apply })
      if (op.action === 'update') {
        expect(op.revision).toBe('r1')
        expect(op.values).toEqual({ title: 'Testvorlage' })
      }
      if (p_apply && lost > 0) {
        lost--
        return route.fulfill({ status: 504, json: { code: '57014', message: 'private backend content' } })
      }
      return reply({
        format: 'luminovia.platform.result',
        version: 1,
        applied: p_apply,
        results: [
          {
            key: 'record',
            kind: 'course_template',
            action: op.action,
            id,
            revision: 'r1',
            values: { title: 'Testvorlage', archived_at: null },
            editable: ['title'],
          },
        ],
      })
    }
    if (path === 'personal_calendar_window' || path === 'global_calendar_events')
      return reply({ items: [], has_more: false, next_cursor: null })
    return reply([])
  })
  await signIn(page, ['courses.manage'])
  await page.goto('/admin/platform/json')
  const editor = page.getByLabel('Plattformplan', { exact: true })
  await expect(editor).toBeVisible()
  await page.getByLabel('Datensatz-ID', { exact: true }).fill(id)
  const click = async (name: string) => page.getByRole('button', { name, exact: true }).click()
  await click('Plan in den Editor laden')
  await click('Vorschau prüfen')
  await expect(page.getByRole('button', { name: 'Werte bearbeiten' })).toBeVisible()
  const download = page.waitForEvent('download')
  await click('Bearbeitbaren Plan exportieren')
  expect((await download).suggestedFilename()).toContain('bearbeiten')
  await click('Werte bearbeiten')
  expect(await editor.inputValue()).not.toContain('archived_at')
  await click('Vorschau prüfen')
  await click('Geprüfte Änderungen speichern')
  await expect(page.getByRole('alert')).toContainText('57014')
  await expect(page.getByRole('alert')).not.toContainText('private backend content')
  await click('Geprüfte Änderungen speichern')
  await expect(page.getByRole('heading', { name: 'Übernahme bestätigt' })).toBeVisible()
  expect(requests.map((r) => r.apply)).toEqual([false, false, true, true, true, true, true])
  expect(requests[0]?.id).not.toBe(requests[1]?.id)
  expect(new Set(requests.slice(1).map((r) => r.id)).size).toBe(1)
  await editor.fill('{')
  await click('Vorschau prüfen')
  await expect(page.getByRole('alert')).toContainText('PLAN_INVALID_JSON')
  expect(requests).toHaveLength(7)
  expect(failures).toEqual([])
})
