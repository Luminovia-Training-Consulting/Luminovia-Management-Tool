import { expect, test } from '@playwright/test'
import { actor, signIn } from './isolated-login'

test('legacy organisation and contract pages honour the selected scope', async ({ page }) => {
  const company = {
    id: actor,
    name: 'Beispiel GmbH',
    time_zone: 'Europe/Berlin',
    country: 'DE',
    city: null,
    industry: null,
    tags: [],
    archived_at: null,
  }
  const instant = '2026-03-01T00:00:00Z'
  const record = {
    id: actor,
    user_id: actor,
    user_name: 'Beispiel',
    title: 'Vereinbarung',
    kind: 'master',
    version: 1,
    status: 'active',
    effective_from: instant,
    created_at: instant,
    expires_at: null,
    acknowledged_at: null,
    document_id: actor,
    document_version_id: actor,
    sha256: 'b'.repeat(64),
  }
  const scopes: boolean[] = []
  const unexpected: string[] = []
  page.on('pageerror', (error) => unexpected.push(error.message))
  await page.route('**/backend/**', (route) => {
    const request = route.request()
    const path = new URL(request.url()).pathname.split('/').pop()!
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'session_directory':
        return reply(['management'])
      case 'organisation_directory':
        return reply(request.postDataJSON().p_lookup === 'notes' ? 'Notiz' : [company])
      case 'contract_records':
        scopes.push(request.postDataJSON().p_all)
        return reply([record])
      case 'commercial_access':
        return reply({ can_manage_contracts: true })
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'company_lecturer_roster':
        return reply({ items: [], has_more: false })
      case 'company_class_directory':
        return reply([])
      case 'company_lecturer_blocks':
        return reply([])
    }
    unexpected.push(path)
    return reply(null)
  })
  await signIn(page, ['organisations.manage', 'contracts.manage', 'contracts.read'])
  await page.goto('/admin/clients')
  await page.getByRole('button', { name: /^Beispiel GmbH/ }).click()
  await page.getByRole('button', { name: 'Unternehmen bearbeiten' }).click()
  await expect(page.getByLabel('Name', { exact: true })).toHaveValue(company.name)
  await expect(page.locator('textarea')).toHaveValue('Notiz')
  await page.goto('/contracts')
  await expect(page.getByRole('button', { name: 'Vertrag registrieren' })).toBeVisible()
  await expect(page.getByText('Vereinbarung', { exact: true })).toBeVisible()
  await page.goto('/profile/contracts')
  await expect(page.getByText('Vereinbarung', { exact: true })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Vertrag registrieren' })).toHaveCount(0)
  expect(scopes).toEqual([true, false])
  expect(unexpected).toEqual([])
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
})
