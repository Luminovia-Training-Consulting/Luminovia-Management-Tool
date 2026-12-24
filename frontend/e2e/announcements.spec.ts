import { test, expect } from '@playwright/test'
import { signIn, actor } from './isolated-login'

test('Acknowledge only the linked revision, then review and publish a versioned draft', async ({ page }) => {
  const id = crypto.randomUUID(),
    revision = crypto.randomUUID(),
    draftId = crypto.randomUUID(),
    now = new Date().toISOString()
  const before = new Date(Date.now() - 86400000).toISOString(),
    after = new Date(Date.now() + 86400000).toISOString()
  const common = {
    announcement_id: id,
    title_de: 'Ferienplan',
    body_de: 'Im Juli',
    title_en: 'Holidays',
    body_en: 'In July',
    important: true,
    starts_at: before,
    ends_at: after,
    time_zone: 'Europe/Berlin',
    audience_roles: ['client'],
    created_at: now,
    created_by: actor,
  }
  const current = { ...common, id: revision, revision: 1, acknowledged_at: null, published_at: now }
  const draft = { ...common, id: draftId, title_de: 'Neuer Ferienplan', revision: 2 }
  let published = false
  const detail = () => ({
    id,
    version: published ? 4 : 3,
    draft,
    published: published ? { ...draft, published_at: now } : current,
    updated_at: now,
    archived_at: null,
  })
  const pageResult = (items: unknown[]) => ({ items, has_more: false, next_cursor: null, as_of: now })
  const errors: string[] = []
  page.on('pageerror', (err) => errors.push(err.message))
  await page.route('**/backend/**', async (route) => {
    const req = route.request(),
      name = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'session_directory':
        return reply(['admin'])
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'announcements':
        return reply(pageResult([current]))
      case 'announcement':
        expect(req.postDataJSON()).toEqual({ p_revision_id: revision })
        return reply(current)
      case 'acknowledge_announcement':
        expect(req.postDataJSON()).toEqual({ p_revision_id: revision })
        return reply(now)
      case 'admin_announcements':
        return reply(
          pageResult([
            {
              ...detail(),
              title_de: draft.title_de,
              title_en: draft.title_en,
              state: 'published',
              draft_revision_id: draftId,
              published_revision_id: published ? draftId : revision,
              has_draft: !published,
            },
          ]),
        )
      case 'admin_announcement':
        return reply(detail())
      case 'manage_announcement': {
        expect(req.postDataJSON()).toMatchObject({
          p_id: id,
          p_action: 'publish',
          p_expected_version: 3,
          p_payload: {},
          p_request_id: expect.any(String),
        })
        published = true
        return reply(detail())
      }
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['announcements.manage'])
  await page.goto('/announcements?revision=' + revision)
  await expect(page.getByRole('heading', { name: 'Ferienplan' })).toHaveCount(1)
  await page.getByRole('button', { name: 'Gelesen bestätigen' }).click()
  await expect(page.getByRole('button', { name: 'Bestätigt', exact: true })).toBeDisabled()
  await page.getByRole('link', { name: 'Verwalten', exact: true }).click()
  await expect(page).toHaveURL(/\/admin\/announcements(?:$|\?)/)
  await page.getByRole('button', { name: 'Veröffentlichen', exact: true }).click()
  const panel = page.getByRole('dialog')
  await expect(panel.getByRole('heading', { name: 'Neuer Ferienplan' })).toBeVisible()
  expect(published).toBe(false)
  await panel.getByRole('button', { name: 'Jetzt veröffentlichen' }).click()
  await expect(page.getByText('Änderung bestätigt.')).toBeVisible()
  expect(published).toBe(true)
  expect(errors).toEqual([])
})
