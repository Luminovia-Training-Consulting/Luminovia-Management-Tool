import { test, expect } from '@playwright/test'
import { signIn, actor } from './isolated-login'
test('Edit a chat message with an explicit room mention, then inspect privacy controls', async ({ page }) => {
  const id = crypto.randomUUID(),
    other = crypto.randomUUID()
  const room = {
    id,
    kind: 'dm',
    owner_id: null,
    title: 'Besprechung',
    unread_count: 0,
    manual_unread: false,
    personal_deleted: false,
    last_message_at: null,
    last_message_preview: null,
    muted: false,
  }
  const message = {
    id: crypto.randomUUID(),
    sender_id: actor,
    room_id: id,
    sender_name: 'Mark',
    body: 'Hallo',
    created_at: new Date().toISOString(),
    content_version: 3,
    deleted_at: null,
    edited_at: null,
    document_id: null,
    reactions: [],
    mentions: [] as { user_id: string; display_name: string }[],
  }
  const person = { user_id: other, display_name: 'Anna' }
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
      case 'chat_rooms_with_manual_unread':
        return reply([room])
      case 'chat_personal_archives':
      case 'chat_pinned_rooms':
        return reply([])
      case 'chat_retention_policy':
        return reply({ hours: null, default_hours: 168, version: 0, can_edit: false })
      case 'chat_history_page':
        return reply([message])
      case 'chat_mention_candidates':
        return reply([person])
      case 'edit_message_with_mentions': {
        expect(req.postDataJSON()).toEqual({
          p_message_id: message.id,
          p_client_id: expect.any(String),
          p_body: 'Guten Morgen',
          p_expected_version: 3,
          p_mention_ids: [other],
        })
        message.body = 'Guten Morgen'
        message.mentions = [person]
        message.content_version++
        return reply(null)
      }
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, [])
  await page.goto('/chat?room=' + id)
  const click = (name: string) => page.getByRole('button', { name, exact: true }).click()
  await click('Nachrichtenaktionen')
  await click('Bearbeiten')
  await page.getByRole('textbox', { name: 'Nachricht bearbeiten' }).fill('Guten Morgen')
  await click('Anna')
  await click('Änderung speichern')
  await expect(page.getByText('Guten Morgen')).toBeVisible()
  await expect(page.getByText('@Anna')).toBeVisible()
  await click('Gesprächsdetails')
  await expect(page.getByRole('button', { name: 'Für mich entfernen' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Gruppe speichern' })).toHaveCount(0)
  expect(errors).toEqual([])
})
test('Open the Dozierenden-Lounge and remove a chat only for me from the list', async ({ page }) => {
  const dm = crypto.randomUUID(),
    lounge = crypto.randomUUID()
  const base = {
    owner_id: null,
    unread_count: 0,
    manual_unread: false,
    personal_deleted: false,
    last_message_at: null,
    last_message_preview: null,
    muted: false,
  }
  const rooms = [
    { ...base, id: dm, kind: 'dm', title: 'Besprechung' },
    { ...base, id: lounge, kind: 'general', title: 'Allgemein' },
  ]
  const cleared: unknown[] = []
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
      case 'chat_rooms_with_manual_unread':
        return reply(rooms)
      case 'chat_personal_archives':
      case 'chat_pinned_rooms':
      case 'chat_history_page':
        return reply([])
      case 'clear_personal_chat':
        cleared.push(req.postDataJSON())
        rooms[0]!.personal_deleted = true
        return reply(null)
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, [])
  await page.goto('/chat')
  await page.getByRole('button', { name: /^Dozierenden-Lounge\b/ }).click()
  await expect(page).toHaveURL(new RegExp('room=' + lounge))
  const back = page.getByRole('button', { name: 'Zurück zur Chatliste' })
  if (await back.isVisible()) await back.click()
  await page.getByRole('button', { name: 'Chat für mich löschen: Besprechung' }).click()
  await page.getByRole('button', { name: 'Chat für mich löschen', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Chat für mich löschen: Besprechung' })).toHaveCount(0)
  expect(cleared).toEqual([{ p_room_id: dm }])
  expect(errors).toEqual([])
})
