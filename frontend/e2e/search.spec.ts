import { test, expect } from '@playwright/test'
import { signIn } from './isolated-login'
test('private portal search runs debounced once per term, follows cursors and removes results on denial', async ({
  page,
}) => {
  const id = '7c680159-342a-4326-95d2-8f7658b7529e'
  const rows = [{ kind: 'files', title: 'Kursmaterial', url: '/files?q=detail', id, detail: 'PDF' }]
  const calls: Array<{ query: string; after: string | null }> = []
  await page.route('**/rpc/unified_search', async (route) => {
    const args = route.request().postDataJSON()
    calls.push({ query: args.p_query, after: args.p_after_id })
    if (calls.length === 3)
      return route.fulfill({ status: 403, json: { code: '42501', message: 'private hints' } })
    expect(args.p_after_id).toBe(calls.length === 1 ? null : id)
    return route.fulfill({
      json: {
        items: rows,
        has_more: calls.length === 1,
        next_cursor: calls.length === 1 ? { id, title: 'kursmaterial', kind: 'files' } : null,
      },
    })
  })
  await signIn(page)
  await page.getByRole('link', { name: 'Portal durchsuchen', exact: true }).click()
  await expect(page).toHaveURL(/\/search(?:$|\?)/)
  const field = page.getByRole('searchbox', { name: 'Suchbegriff' })
  await field.fill('K')
  await page.waitForTimeout(500)
  expect(calls).toHaveLength(0)
  await field.fill('Kursmaterial')
  const file = page.getByRole('link', { name: /Kursmaterial/ })
  await expect(file).toHaveAttribute('href', '/files#document=' + id)
  await expect.poll(() => calls.length).toBe(2)
  expect(calls).toEqual([
    { query: 'Kursmaterial', after: null },
    { query: 'Kursmaterial', after: id },
  ])
  await expect(page).toHaveURL(/\/search$/)
  await expect(file).toHaveCount(1)
  await page.getByRole('button', { name: 'Suchen', exact: true }).click()
  await expect(page.getByText('Kein Zugriff', { exact: true })).toBeVisible()
  await expect(file).toHaveCount(0)
  await expect(page.getByText('private hints')).toHaveCount(0)
})
