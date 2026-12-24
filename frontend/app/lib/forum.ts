import { z } from 'zod'
import { forumDocument, forumMessage, type ForumNode } from './forum-document'
import { fetchPortalQuery, invalidatePortalQueriesForUser } from './query-client'

const FORUM_ACCESS_CACHE_KEY = 'forum:access'
const FORUM_CATEGORIES_CACHE_KEY = 'forum:categories'
const FORUM_CACHE_TTL_MS = 5 * 60_000
const id = z.uuid(),
  instant = z.iso.datetime({ offset: true })
export const forumAccess = z.object({ can_author: z.literal(true), can_moderate_forum: z.boolean() })
const category = z.object({
  id,
  kind: z.literal('forum'),
  slug: z.string(),
  label_de: z.string(),
  label_en: z.string(),
  archived: z.boolean(),
})
const thread = z.object({
  id,
  title: z.string(),
  category_id: id,
  category_label_de: z.string(),
  category_label_en: z.string(),
  owner_id: id,
  owner_name: z.string().nullable(),
  locked: z.boolean(),
  pinned: z.boolean(),
  archived: z.boolean(),
  metadata_version: z.number().int().positive().optional(),
  accepted_post_id: id.nullable(),
  post_count: z.number().int().nonnegative(),
  subscribed: z.boolean(),
  created_at: instant,
  updated_at: instant,
})
const post = z
  .object({
    id,
    thread_id: id,
    author_id: id,
    author_name: z.string().nullable(),
    content: z.unknown(),
    created_at: instant,
    edited_at: instant.nullable(),
    deleted_at: instant.nullable(),
    version: z.number().int().positive(),
  })
  .transform((row) => ({ ...row, content: forumDocument(row.deleted_at ? { type: 'doc' } : row.content) }))
const report = z.object({
  id,
  post_id: id,
  thread_id: id,
  reason: z.string(),
  status: z.string(),
  reporter_name: z.string().nullable(),
  created_at: instant,
})
export type ForumCategory = z.infer<typeof category>
export type ForumThread = z.infer<typeof thread>
export type ForumPost = z.infer<typeof post>
export type ForumReport = z.infer<typeof report>
export type ForumRequest = (name: string, args?: Record<string, unknown>) => Promise<unknown>
export type ForumContext = {
  actor: string
  moderator: boolean
  categories: ForumCategory[]
  selected?: ForumThread
  posts: ForumPost[]
  reports: ForumReport[]
}
const denied = (): never => {
  throw Object.assign(new Error('forum_denied'), { status: 403 })
}
export function invalidateForumCategories(actor: string) {
  invalidatePortalQueriesForUser(actor, FORUM_CATEGORIES_CACHE_KEY)
}
export async function readForum(
  request: ForumRequest,
  actor: string,
  filter: {
    search: string
    category: string
    archived: boolean
    thread?: string
    reports?: boolean
    compose?: boolean
  },
  options?: { cache?: boolean; signal?: AbortSignal },
) {
  const accessRaw = options?.cache
    ? await fetchPortalQuery(
        {
          userId: actor,
          key: FORUM_ACCESS_CACHE_KEY,
          ttlMs: FORUM_CACHE_TTL_MS,
          signal: options.signal,
        },
        () => request('knowledge_access'),
      )
    : await request('knowledge_access')
  const access = forumAccess.safeParse(accessRaw)
  if (!access.success) return denied()
  const moderator = access.data.can_moderate_forum
  if (filter.reports && !moderator) return denied()
  const categoriesRaw = options?.cache
    ? await fetchPortalQuery(
        {
          userId: actor,
          key: FORUM_CATEGORIES_CACHE_KEY,
          ttlMs: FORUM_CACHE_TTL_MS,
          signal: options.signal,
        },
        () => request('knowledge_categories', { p_kind: 'forum' }),
      )
    : await request('knowledge_categories', { p_kind: 'forum' })
  const categories = z.array(category).parse(categoriesRaw)
  const context: ForumContext = { actor, moderator, categories, posts: [], reports: [] }
  const unavailable =
    !!filter.category && !categories.some((item) => !item.archived && item.id === filter.category)
  const archived = moderator && filter.archived
  if (filter.reports)
    context.reports = z
      .array(report)
      .max(200)
      .parse(await request('forum_reports'))
  if (filter.thread !== undefined && !filter.compose) {
    if (!id.safeParse(filter.thread).success) return denied()
    const key = filter.thread.toLowerCase()
    const [item, posts] = await Promise.all([
      request('forum_thread', { p_id: key }),
      request('forum_posts', { p_thread_id: key }),
    ])
    context.selected = thread.parse(item)
    context.posts = z.array(post).max(500).parse(posts)
    if (
      context.selected.id !== key ||
      (context.selected.archived && !moderator) ||
      context.posts.some((row) => row.thread_id !== key) ||
      new Set(context.posts.map((item) => item.id)).size !== context.posts.length
    )
      return denied()
  }
  const list =
    unavailable || filter.compose || context.selected || filter.reports
      ? []
      : z.array(thread).parse(
          await request('forum_threads_list', {
            p_search: filter.search,
            p_category_id: filter.category || null,
            p_include_archived: archived,
          }),
        )
  if (
    list.some(
      (row) => (!archived && row.archived) || (filter.category && row.category_id !== filter.category),
    )
  )
    return denied()
  return { context, list, unavailable }
}
export const editable = (thread: ForumThread) => !thread.locked && !thread.archived
export function postPermissions(state: ForumContext, item: ForumPost) {
  const selected = state.selected
  const open = !!selected && editable(selected),
    visible = !!selected && !item.deleted_at && item.thread_id === selected.id
  return {
    edit: visible && open && item.author_id === state.actor,
    remove: visible && (state.moderator || (open && item.author_id === state.actor)),
    accept:
      visible &&
      state.posts.findIndex((post) => post.id === item.id) > 0 &&
      (selected?.owner_id === state.actor || state.moderator),
    quote: visible && open && state.posts.length < 500,
    report: visible,
  }
}
export const forumCategorySchema = z.object({
  slug: z
    .string()
    .trim()
    .min(1)
    .max(80)
    .regex(/^[a-z0-9]+(-[a-z0-9]+)*$/),
  label_de: z.string().trim().min(1).max(120),
  label_en: z.string().trim().min(1).max(120),
  archived: z.boolean(),
})
type Topic = { title: string; category: string }
export type ForumAction =
  | ({ action: 'create'; message: string } & Topic)
  | ({ action: 'metadata' } & Topic)
  | { action: 'reply'; message: string; quote: string; key: string }
  | { action: 'edit'; id: string; content: ForumNode }
  | { action: 'remove' | 'accept' | 'quote' | 'resolve'; id: string }
  | { action: 'report'; id: string; reason: string }
  | { action: 'locked' | 'pinned' | 'archived' | 'subscribe' }
  | { action: 'category'; value: z.infer<typeof forumCategorySchema>; id: string | null }
export async function forumAction(request: ForumRequest, state: ForumContext, input: ForumAction) {
  const { moderator, selected, actor } = state
  const write = async (name: string, args: Record<string, unknown>) => {
    await request(name, args)
    return null
  }
  if (input.action === 'category') {
    if (!moderator || (input.id !== null && !state.categories.some((row) => row.id === input.id)))
      return denied()
    const data = forumCategorySchema.parse(input.value)
    const result = await write('save_knowledge_category', {
      p_id: input.id,
      p_kind: 'forum',
      p_slug: data.slug,
      p_label_de: data.label_de,
      p_label_en: data.label_en,
      p_archived: data.archived,
    })
    invalidateForumCategories(actor)
    return result
  }
  if (input.action === 'resolve') {
    const found = state.reports.find((row) => row.id === input.id)
    if (!found || !moderator) return denied()
    return write('resolve_forum_report', { p_report_id: found.id, p_resolved: found.status !== 'resolved' })
  }
  if (input.action === 'create' || input.action === 'metadata') {
    if (!state.categories.some((item) => item.id === input.category && !item.archived)) return denied()
    const args = {
      p_category_id: input.category,
      p_title: z.string().trim().min(1).max(200).parse(input.title),
    }
    if (input.action === 'create')
      return id.parse(
        await request('create_forum_thread', { ...args, p_content: forumMessage(input.message) }),
      )
    if (
      !selected ||
      !selected.metadata_version ||
      (!moderator && (!editable(selected) || actor !== selected.owner_id))
    )
      return denied()
    return write('edit_forum_thread_metadata', {
      ...args,
      p_thread_id: selected.id,
      p_expected_version: selected.metadata_version,
    })
  }
  if (!selected) return denied()
  const base = { p_thread_id: selected.id }
  switch (input.action) {
    case 'subscribe':
      return write('subscribe_forum_thread', { ...base, p_subscribed: !selected.subscribed })
    case 'pinned':
    case 'locked':
    case 'archived':
      if (!moderator) return denied()
      return write('moderate_forum_thread', {
        ...base,
        p_locked: null,
        p_pinned: null,
        p_archived: null,
        ['p_' + input.action]: !selected[input.action],
      })
    case 'reply':
      if (!editable(selected) || state.posts.length >= 500) return denied()
      return id.parse(
        await request('add_forum_post', {
          ...base,
          p_content: forumMessage(input.message, input.quote),
          p_client_id: id.parse(input.key),
        }),
      )
  }
  const item = state.posts.find((row) => row.id === input.id)
  if (!item || !postPermissions(state, item)[input.action]) return denied()
  switch (input.action) {
    case 'edit':
      return write('edit_forum_post', {
        p_post_id: item.id,
        p_content: forumDocument(input.content, true),
        p_expected_version: item.version,
      })
    case 'remove':
      return write('delete_forum_post', { p_post_id: item.id })
    case 'accept':
      return write('accept_forum_answer', {
        ...base,
        p_post_id: selected.accepted_post_id === item.id ? null : item.id,
      })
    case 'report':
      return write('report_forum_post', {
        p_post_id: item.id,
        p_reason: z.string().trim().min(5).max(2000).parse(input.reason),
      })
    case 'quote':
      return z
        .string()
        .trim()
        .min(1)
        .max(40000)
        .parse(await request('forum_quote', { ...base, p_post_id: item.id }))
  }
}
