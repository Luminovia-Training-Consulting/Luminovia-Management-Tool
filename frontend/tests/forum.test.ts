import { describe, it, expect, vi } from 'vitest'
import { forumAction, readForum, postPermissions, type ForumContext } from '../app/lib/forum'
import { forumDocument, forumMessage, forumLink, forumText } from '../app/lib/forum-document'
const id = crypto.randomUUID(),
  actor = crypto.randomUUID(),
  cat = crypto.randomUUID(),
  date = new Date().toISOString()
const topic = {
  id,
  owner_id: actor,
  title: 'Kurs',
  owner_name: null,
  category_id: cat,
  category_label_de: 'Fragen',
  category_label_en: 'Questions',
  subscribed: false,
  archived: false,
  locked: false,
  pinned: false,
  metadata_version: 3,
  post_count: 2,
  accepted_post_id: null,
  created_at: date,
  updated_at: date,
}
const first = {
  id: crypto.randomUUID(),
  thread_id: id,
  author_id: actor,
  author_name: null,
  version: 4,
  content: forumMessage('Frage'),
  edited_at: null,
  created_at: date,
  deleted_at: null,
}
const second = { ...first, id: crypto.randomUUID(), author_id: crypto.randomUUID() }
const state: ForumContext = {
  categories: [
    { id: cat, kind: 'forum', slug: 'fragen', label_de: 'Fragen', label_en: 'Questions', archived: false },
  ],
  actor,
  moderator: false,
  selected: topic,
  posts: [first, second],
  reports: [],
}
const filter = { search: '', category: '', archived: true }
describe('Forum', () => {
  it('fails closed before reading the directory or moderation reports', async () => {
    for (const access of [
      { can_author: true, can_moderate_forum: false },
      { can_author: false, can_moderate_forum: true },
    ]) {
      const rpc = vi.fn().mockResolvedValue(access)
      await expect(readForum(rpc, actor, { ...filter, reports: true })).rejects.toMatchObject({ status: 403 })
      expect(rpc).toHaveBeenCalledTimes(1)
    }
  })
  it('never broadens a missing category or sends an unauthorized archive filter', async () => {
    const rpc = vi.fn().mockResolvedValue({ can_author: true, can_moderate_forum: false })
    for (const category of [cat, '']) {
      rpc.mockResolvedValueOnce({ can_author: true, can_moderate_forum: false }).mockResolvedValueOnce([])
      if (!category) rpc.mockResolvedValueOnce([])
      await readForum(rpc, actor, { ...filter, category })
    }
    expect(rpc).toHaveBeenCalledTimes(5)
    expect(rpc).toHaveBeenLastCalledWith('forum_threads_list', {
      p_category_id: null,
      p_search: '',
      p_include_archived: false,
    })
  })
  it('prevents cross-thread reads and erases deleted content', async () => {
    const rpc = vi
      .fn()
      .mockResolvedValueOnce({ can_author: true, can_moderate_forum: false })
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce(topic)
      .mockResolvedValueOnce([{ ...first, deleted_at: date }])
    const { context } = await readForum(rpc, actor, { ...filter, thread: id })
    expect(forumText(context.posts[0]!.content)).toBe('')
    expect(Object.values(postPermissions(context, context.posts[0]!)).some(Boolean)).toBe(false)
    rpc
      .mockResolvedValueOnce({ can_author: true, can_moderate_forum: false })
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce(topic)
      .mockResolvedValueOnce([{ ...first, thread_id: actor }])
    await expect(readForum(rpc, actor, { ...filter, thread: id })).rejects.toMatchObject({ status: 403 })
  })
  it('pins edits to the exact version, rejects moderation and edits by others', async () => {
    const rpc = vi.fn()
    await expect(forumAction(rpc, state, { action: 'locked' })).rejects.toMatchObject({ status: 403 })
    await expect(forumAction(rpc, state, { action: 'accept', id: first.id })).rejects.toMatchObject({
      status: 403,
    })
    await expect(
      forumAction(rpc, state, { action: 'edit', id: second.id, content: second.content }),
    ).rejects.toMatchObject({ status: 403 })
    expect(rpc).not.toHaveBeenCalled()
    await forumAction(rpc, state, { action: 'edit', id: first.id, content: first.content })
    expect(rpc).toHaveBeenLastCalledWith('edit_forum_post', {
      p_post_id: first.id,
      p_expected_version: 4,
      p_content: first.content,
    })
    await forumAction(rpc, { ...state, moderator: true }, { action: 'locked' })
    expect(rpc).toHaveBeenLastCalledWith('moderate_forum_thread', {
      p_thread_id: id,
      p_archived: null,
      p_pinned: null,
      p_locked: true,
    })
  })
  it('uses server quotes and idempotent reply keys, blocks closed threads', async () => {
    const rpc = vi.fn().mockResolvedValueOnce('Zitat').mockResolvedValueOnce(first.id)
    const quote = await forumAction(rpc, state, { action: 'quote', id: second.id })
    const payload = { action: 'reply', message: 'Danke', key: crypto.randomUUID(), quote: quote! } as const
    await expect(
      forumAction(rpc, { ...state, selected: { ...topic, locked: true } }, payload),
    ).rejects.toMatchObject({ status: 403 })
    await forumAction(rpc, state, payload)
    expect(rpc).toHaveBeenLastCalledWith('add_forum_post', {
      p_thread_id: id,
      p_content: forumMessage('Danke', 'Zitat'),
      p_client_id: payload.key,
    })
  })
  it('rejects unsafe links and unbounded documents', () => {
    for (const href of ['javascript:evil', '//other', '/\\other', 'data:text/html,test'])
      expect(forumLink(href)).toBeNull()
    expect(forumLink('/help')).toBe('/help')
    expect(() => forumMessage('a'.repeat(40001))).toThrow()
    expect(() => forumDocument({ type: 'doc', content: [{ type: 'script' }] })).toThrow()
  })
})
