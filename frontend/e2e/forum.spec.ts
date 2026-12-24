import { test, expect } from '@playwright/test'
import { signIn, actor } from './isolated-login'
test('Forum redirects a legacy link, renders activity, replies with a quote and locks the topic', async ({
  page,
}) => {
  const id = crypto.randomUUID(),
    cat = crypto.randomUUID(),
    date = new Date().toISOString()
  const topic = {
    id,
    owner_id: actor,
    title: 'Kursstart',
    owner_name: 'Marie',
    category_id: cat,
    category_label_de: 'Fragen',
    category_label_en: 'Questions',
    subscribed: false,
    archived: false,
    locked: false,
    pinned: false,
    metadata_version: 3,
    post_count: 1,
    accepted_post_id: null,
    created_at: date,
    updated_at: date,
  }
  const first = {
    id: crypto.randomUUID(),
    thread_id: id,
    author_id: actor,
    author_name: 'Marie',
    version: 4,
    content: {
      type: 'doc',
      content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Wann geht es los?' }] }],
    },
    edited_at: null,
    created_at: date,
    deleted_at: null,
  }
  const posts = [first]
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
      case 'knowledge_access':
        return reply({ can_author: true, can_moderate_forum: true })
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'knowledge_categories':
        return reply([
          {
            id: cat,
            kind: 'forum',
            slug: 'fragen',
            label_de: 'Fragen',
            label_en: 'Questions',
            archived: false,
          },
        ])
      case 'forum_threads_list':
        return reply([topic])
      case 'forum_thread':
        return reply(topic)
      case 'forum_posts':
        return reply(posts)
      case 'forum_quote':
        return reply('Wann geht es los?')
      case 'add_forum_post': {
        const args = req.postDataJSON()
        expect(args.p_thread_id).toBe(id)
        expect(args.p_content.content[0].type).toBe('blockquote')
        const item = { ...first, id: crypto.randomUUID(), content: args.p_content }
        posts.push(item)
        return reply(item.id)
      }
      case 'moderate_forum_thread':
        topic.locked = req.postDataJSON().p_locked
        return reply(null)
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, [])
  await page.goto('/forum?q=Kurs')
  await expect(page).toHaveURL(/\/chats\/forum\?q=Kurs/)
  await page.getByRole('link', { name: /Kursstart/ }).click()
  await page.getByRole('button', { name: 'Zitieren' }).click()
  await expect(page.locator('blockquote')).toBeVisible()
  await page.getByLabel('Antwort', { exact: true }).fill('Um zwölf Uhr.')
  await page.getByRole('button', { name: 'Antwort senden' }).click()
  await expect(page.getByText('Um zwölf Uhr.')).toBeVisible()
  await page.getByRole('button', { name: 'Sperren', exact: true }).click()
  await expect(page.getByText('Keine weiteren Antworten möglich.')).toBeVisible()
  expect(errors).toEqual([])
})
