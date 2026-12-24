import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'

const id = '72965a78-2499-4edd-bddc-4c885caaa430'
const version = '53536fae-7551-431c-b15e-f0e035a261f9'
const at = '2026-03-01T00:00:00.123221Z'
const row = {
  id,
  owner_id: actor,
  uploaded_by: actor,
  scope: 'personal',
  room_id: null,
  job_id: null,
  kind: 'material',
  status: 'clean',
  original_name: 'Test.txt',
  mime_type: 'text/plain',
  size_bytes: 3,
  created_at: at,
  current_version_id: version,
  deleted_at: null,
  personal_tags: ['ABC'],
  personal_version: 2,
  personal_folder: 'Privat',
}
test('library renders scoped links, versions and preview without public URLs or mutations', async ({
  page,
}) => {
  const unexpected: string[] = []
  const transfers: unknown[] = []
  page.on('pageerror', (error) => unexpected.push(error.message))
  await page.route('**/backend/**', (route) => {
    const request = route.request()
    const path = new URL(request.url()).pathname.split('/').pop()!
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'session_directory':
        return reply(['lecturer'])
      case 'archived_personal_materials':
        return reply([{ id: version, original_name: 'Archiv.txt', archived_at: at }])
      case 'document_discovery':
        return reply({ items: [row], has_more: false, next_cursor: null })
      case 'document_index':
        if (request.postDataJSON().p_lookup === 'versions')
          return reply([
            {
              id: version,
              version: 2,
              status: 'clean',
              original_name: 'Test.txt',
              created_at: at,
              sha256: 'b'.repeat(64),
            },
          ])
        if (request.postDataJSON().ids?.[0] === id) return reply([row])
        break
      case 'access':
        return reply({ can_admin: true, kinds: ['document'] })
      case 'preview':
        return reply({
          plan_id: version,
          id,
          kind: 'document',
          label: 'Test.txt',
          expires_at: '2999-01-01T00:00:00Z',
          can_confirm: true,
          blockers: [],
          counts: { documents: 1 },
        })
      case 'files':
        transfers.push(request.postDataJSON())
        return route.fulfill({ body: 'abc', contentType: 'application/octet-stream' })
    }
    unexpected.push(path)
    return reply(null)
  })
  await signIn(page, [])
  await page.goto('/files?document=' + id + '&q=Test')
  await expect(page.getByRole('button', { name: 'Vorschau' })).toBeVisible()
  await expect(page).toHaveURL(new RegExp('/files#document=' + id + '$'))
  await page.getByRole('button', { name: 'Vorschau' }).click()
  const previewDialog = page.getByRole('dialog', { name: 'Test.txt' })
  await expect(previewDialog).toBeVisible()
  await expect(previewDialog.getByText('abc', { exact: true })).toBeVisible()
  await previewDialog.getByRole('button', { name: 'Schließen' }).first().click()
  await expect(previewDialog).toHaveCount(0)
  await page.getByRole('button', { name: 'Endgültig löschen' }).click()
  await expect(page.getByText('Dokument endgültig löschen')).toBeVisible()
  await page.getByRole('button', { name: 'Abbrechen' }).click()
  await page.getByRole('button', { name: 'Versionen anzeigen' }).click()
  await expect(page.getByRole('button', { name: 'Version 2 laden' })).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await page.goto('/files')
  await page.getByRole('tab', { name: 'Archiv' }).click()
  await page.getByRole('button', { name: 'Wiederherstellen' }).click()
  await page.getByRole('button', { name: 'Abbrechen' }).click()
  await page.getByRole('tab', { name: 'Dateien' }).click()
  await page.getByRole('button', { name: 'Mehrere auswählen' }).click()
  await page.getByRole('button', { name: 'Geladene auswählen' }).click()
  await expect(page.getByRole('button', { name: 'ZIP laden (1)' })).toBeEnabled()
  await page.getByRole('button', { name: 'Abbrechen' }).click()
  await page.getByRole('button', { name: /Test\.txt\s+Material/ }).click()
  await page.getByRole('button', { name: 'Ordner und Tags' }).click()
  await expect(page.getByLabel('Mein Ordner')).toHaveValue('Privat')
  await page.goto('/admin/files')
  await expect(page.getByText('Kein Zugriff', { exact: true })).toBeVisible()
  expect(transfers).toEqual([{ action: 'download', id, version_id: version }])
  expect(unexpected).toEqual([])
})
