import type { LocationQueryRaw } from 'vue-router'
import { z } from 'zod'
import { forumDocument, forumText, forumToText, type ForumNode } from './forum-document'
import { fetchPortalQuery, invalidatePortalQueriesForUser } from './query-client'

const WIKI_ACCESS_CACHE_KEY = 'wiki:access'
const WIKI_CATEGORIES_CACHE_KEY = 'wiki:categories'
const WIKI_CACHE_TTL_MS = 5 * 60_000

const uuidSchema = z.uuid()
const instantSchema = z.iso.datetime({ offset: true })

export const wikiLocaleSchema = z.enum(['de', 'en'])
export const wikiStatusSchema = z.enum(['draft', 'published', 'archived'])

export const wikiAccessSchema = z.object({
  can_author: z.boolean(),
  can_publish_wiki: z.boolean(),
  can_moderate_forum: z.boolean(),
})

export const wikiCategorySchema = z.object({
  id: uuidSchema,
  kind: z.literal('wiki'),
  slug: z.string(),
  label_de: z.string(),
  label_en: z.string(),
  archived: z.boolean(),
})

export const wikiPageSummarySchema = z.object({
  id: uuidSchema,
  title: z.string(),
  locale: wikiLocaleSchema,
  category_id: uuidSchema,
  category_label_de: z.string().nullable(),
  category_label_en: z.string().nullable(),
  owner_id: uuidSchema.nullable(),
  owner_name: z.string().nullable(),
  status: wikiStatusSchema,
  version: z.number().int().positive(),
  published_version: z.number().int().positive().nullable(),
  has_draft: z.boolean(),
  updated_at: instantSchema,
})

export const wikiPageDetailSchema = wikiPageSummarySchema.extend({
  content: z.unknown().transform((raw) => forumDocument(raw)),
})

export const wikiRevisionSchema = z.object({
  version: z.number().int().positive(),
  title: z.string(),
  locale: wikiLocaleSchema,
  editor_name: z.string().nullable(),
  created_at: instantSchema,
  published: z.boolean(),
  content: z.unknown().transform((raw) => forumDocument(raw)),
})

export const wikiAttachmentSchema = z.object({
  id: uuidSchema,
  version_id: uuidSchema,
  name: z.string(),
})

export const wikiAttachmentAccessSchema = z.object({
  id: uuidSchema,
  version_id: uuidSchema,
  name: z.string(),
  mime_type: z.string().nullable(),
  sha256: z.string().nullable(),
})

export const wikiCourseTemplateSchema = z.object({
  template_id: uuidSchema,
  title: z.string(),
  archived: z.boolean(),
})

export const wikiCourseTemplateChoiceSchema = z.object({
  id: uuidSchema,
  title: z.string(),
})

export const wikiSaveResultSchema = z.object({
  page_id: uuidSchema,
  version: z.number().int().positive(),
  published_version: z.number().int().positive().nullable(),
})

export type WikiLocale = z.infer<typeof wikiLocaleSchema>
export type WikiStatus = z.infer<typeof wikiStatusSchema>
export type WikiAccess = z.infer<typeof wikiAccessSchema>
export type WikiCategory = z.infer<typeof wikiCategorySchema>
export type WikiPageSummary = z.infer<typeof wikiPageSummarySchema>
export type WikiPageDetail = z.infer<typeof wikiPageDetailSchema>
export type WikiRevision = z.infer<typeof wikiRevisionSchema>
export type WikiAttachment = z.infer<typeof wikiAttachmentSchema>
export type WikiAttachmentAccess = z.infer<typeof wikiAttachmentAccessSchema>
export type WikiCourseTemplate = z.infer<typeof wikiCourseTemplateSchema>
export type WikiCourseTemplateChoice = z.infer<typeof wikiCourseTemplateChoiceSchema>
export type WikiSaveResult = z.infer<typeof wikiSaveResultSchema>
export type WikiRequest = (name: string, args?: Record<string, unknown>) => Promise<unknown>
export type WikiListFilter = {
  search?: string
  locale?: WikiLocale | ''
  categoryId?: string
  includeArchived?: boolean
}
export type WikiSaveInput = {
  id: string | null
  title: string
  locale: WikiLocale
  categoryId: string
  content: ForumNode
  status: WikiStatus
  expectedVersion?: number | null
}
export type WikiQueryMap = LocationQueryRaw
export type LegacyWikiRedirect = {
  path: '/assistance' | '/chats/forum'
  query: LocationQueryRaw
  hash: string
}

const denied = (): never => {
  throw Object.assign(new Error('wiki_denied'), { status: 403 })
}

export function resolveLegacyWikiRedirect(query: WikiQueryMap, hash = ''): LegacyWikiRedirect | null {
  const raw = query.section
  const section = Array.isArray(raw) ? raw[0] : raw
  if (section !== 'help' && section !== 'support' && section !== 'forum') return null
  const nextQuery: LocationQueryRaw = { ...query }
  delete nextQuery.section
  if (section === 'forum') return { path: '/chats/forum', query: nextQuery, hash }
  if (section === 'support') nextQuery.section = 'support'
  return { path: '/assistance', query: nextQuery, hash }
}

export function canEditWikiPage(
  access: WikiAccess | undefined,
  actorId: string | undefined,
  page: Pick<WikiPageSummary, 'owner_id'>,
): boolean {
  if (!access?.can_author) return false
  return access.can_publish_wiki || (!!actorId && page.owner_id === actorId)
}

export function hasEditableDraftRevision(
  page: Pick<WikiPageSummary, 'status' | 'version' | 'published_version'>,
): boolean {
  return page.status !== 'archived' && page.version !== page.published_version
}

export function canManageWikiLinks(
  access: WikiAccess | undefined,
  actorId: string | undefined,
  page: Pick<WikiPageSummary, 'owner_id' | 'status' | 'version' | 'published_version'>,
): boolean {
  return canEditWikiPage(access, actorId, page) && hasEditableDraftRevision(page)
}

export function wikiStatusMeta(status: WikiStatus): {
  label: string
  color: 'success' | 'warning' | 'neutral'
  icon: string
} {
  switch (status) {
    case 'published':
      return { label: 'Veröffentlicht', color: 'success', icon: 'i-lucide-circle-check' }
    case 'draft':
      return { label: 'Entwurf', color: 'warning', icon: 'i-lucide-file-pen-line' }
    case 'archived':
      return { label: 'Archiviert', color: 'neutral', icon: 'i-lucide-archive' }
  }
}

export function wikiCategoryLabel(
  entry: { category_label_de?: string | null; category_label_en?: string | null } | WikiCategory,
  locale: 'de' | 'en' = 'de',
): string {
  if ('label_de' in entry) {
    return locale === 'en' ? entry.label_en || entry.label_de : entry.label_de || entry.label_en
  }
  const de = entry.category_label_de ?? ''
  const en = entry.category_label_en ?? ''
  return locale === 'en' ? en || de : de || en
}

function makeParagraph(text: string): ForumNode {
  return {
    type: 'paragraph',
    ...(text ? { content: [{ type: 'text', text }] } : {}),
  }
}

function pushListItem(blocks: ForumNode[], listType: 'bulletList' | 'orderedList', text: string) {
  const item: ForumNode = { type: 'listItem', content: [makeParagraph(text)] }
  const last = blocks.at(-1)
  if (last && last.type === listType && last.content) {
    last.content.push(item)
  } else {
    blocks.push({ type: listType, content: [item] })
  }
}

export function wikiTextToDocument(source: string, requireContent = false): ForumNode {
  if (source.includes('\0')) throw new Error('wiki_content')
  const blocks: ForumNode[] = []
  const lines = source.replace(/\r\n/g, '\n').split('\n')
  let codeLines: string[] | null = null
  let codeFenceLength = 0
  let codeLanguage = ''

  for (const line of lines) {
    if (codeLines !== null) {
      const closingFence = /^(`{3,})$/.exec(line.trim())
      if (closingFence?.[1] && closingFence[1].length >= codeFenceLength) {
        const text = codeLines.join('\n')
        const attrs =
          codeLanguage && /^[a-zA-Z0-9_+-]{1,30}$/.test(codeLanguage) ? { language: codeLanguage } : undefined
        blocks.push({
          type: 'codeBlock',
          ...(attrs ? { attrs } : {}),
          ...(text ? { content: [{ type: 'text', text }] } : {}),
        })
        codeLines = null
        codeFenceLength = 0
        codeLanguage = ''
      } else {
        codeLines.push(line)
      }
      continue
    }
    const openingFence = /^(`{3,})(.*)$/.exec(line)
    if (openingFence?.[1]) {
      codeLines = []
      codeFenceLength = openingFence[1].length
      codeLanguage = (openingFence[2] ?? '').trim()
      continue
    }
    if (line.trim() === '---') {
      blocks.push({ type: 'horizontalRule' })
      continue
    }
    const heading = /^(#{1,3}) (.*)$/.exec(line)
    if (heading) {
      const level = heading[1]!.length
      const text = heading[2] ?? ''
      blocks.push({
        type: 'heading',
        attrs: { level },
        ...(text ? { content: [{ type: 'text', text }] } : {}),
      })
      continue
    }
    if (line.startsWith('> ')) {
      blocks.push({ type: 'blockquote', content: [makeParagraph(line.slice(2))] })
      continue
    }
    const bullet = /^[-*] (.*)$/.exec(line)
    if (bullet) {
      pushListItem(blocks, 'bulletList', bullet[1] ?? '')
      continue
    }
    const ordered = /^\d+\. (.*)$/.exec(line)
    if (ordered) {
      pushListItem(blocks, 'orderedList', ordered[1] ?? '')
      continue
    }
    if (line === '' && lines.length === 1) continue
    blocks.push(makeParagraph(line))
  }
  if (codeLines !== null) {
    const text = codeLines.join('\n')
    blocks.push({ type: 'codeBlock', ...(text ? { content: [{ type: 'text', text }] } : {}) })
  }
  const doc = forumDocument({ type: 'doc', ...(blocks.length ? { content: blocks } : {}) }, false)
  const serialized = JSON.stringify(doc)
  if (new TextEncoder().encode(serialized).length > 200_000) throw new Error('wiki_size')
  if (requireContent && !forumText(doc).trim()) throw new Error('wiki_content')
  return doc
}

export function wikiDocumentToText(doc: ForumNode): string {
  return forumToText(doc)
}

export function invalidateWikiCache(actor: string) {
  invalidatePortalQueriesForUser(actor, WIKI_ACCESS_CACHE_KEY)
  invalidatePortalQueriesForUser(actor, WIKI_CATEGORIES_CACHE_KEY)
}

export async function readWikiAccess(
  request: WikiRequest,
  actor: string,
  options?: { cache?: boolean; signal?: AbortSignal },
): Promise<WikiAccess> {
  const raw = options?.cache
    ? await fetchPortalQuery(
        {
          userId: actor,
          key: WIKI_ACCESS_CACHE_KEY,
          ttlMs: WIKI_CACHE_TTL_MS,
          signal: options.signal,
        },
        () => request('knowledge_access'),
      )
    : await request('knowledge_access')
  const parsed = wikiAccessSchema.safeParse(raw)
  if (!parsed.success || !parsed.data.can_author) return denied()
  return parsed.data
}

export async function readWikiCategories(
  request: WikiRequest,
  actor: string,
  options?: { cache?: boolean; signal?: AbortSignal },
): Promise<WikiCategory[]> {
  const raw = options?.cache
    ? await fetchPortalQuery(
        {
          userId: actor,
          key: WIKI_CATEGORIES_CACHE_KEY,
          ttlMs: WIKI_CACHE_TTL_MS,
          signal: options.signal,
        },
        () => request('knowledge_categories', { p_kind: 'wiki' }),
      )
    : await request('knowledge_categories', { p_kind: 'wiki' })
  return z.array(wikiCategorySchema).parse(raw)
}

export async function readWikiPages(
  request: WikiRequest,
  filter: WikiListFilter = {},
): Promise<WikiPageSummary[]> {
  const search = (filter.search ?? '').trim()
  if (search.includes('\0')) throw new Error('wiki_search')
  const categoryId = filter.categoryId ? uuidSchema.parse(filter.categoryId).toLowerCase() : null
  const locale = filter.locale ? wikiLocaleSchema.parse(filter.locale) : null
  const raw = await request('wiki_pages_list', {
    p_search: search || null,
    p_locale: locale,
    p_category_id: categoryId,
    p_include_archived: Boolean(filter.includeArchived),
  })
  return z.array(wikiPageSummarySchema).parse(raw)
}

export async function readWikiPage(request: WikiRequest, pageId: string): Promise<WikiPageDetail> {
  const id = uuidSchema.parse(pageId).toLowerCase()
  const page = wikiPageDetailSchema.parse(await request('wiki_page', { p_id: id }))
  if (page.id !== id) return denied()
  return page
}

export async function readWikiPageHistory(request: WikiRequest, pageId: string): Promise<WikiRevision[]> {
  const id = uuidSchema.parse(pageId).toLowerCase()
  const rows = z.array(wikiRevisionSchema).parse(await request('wiki_page_history', { p_id: id }))
  return [...rows].sort((a, b) => b.version - a.version)
}

export async function readWikiAttachments(request: WikiRequest, pageId: string): Promise<WikiAttachment[]> {
  const id = uuidSchema.parse(pageId).toLowerCase()
  return z.array(wikiAttachmentSchema).parse(await request('wiki_attachments', { p_page_id: id }))
}

export async function readWikiAttachmentAccess(
  request: WikiRequest,
  attachmentId: string,
): Promise<WikiAttachmentAccess> {
  const id = uuidSchema.parse(attachmentId).toLowerCase()
  return wikiAttachmentAccessSchema.parse(await request('wiki_attachment_access', { p_id: id }))
}

export async function readWikiCourseTemplates(
  request: WikiRequest,
  pageId: string,
  organisationId?: string | null,
): Promise<WikiCourseTemplate[]> {
  const id = uuidSchema.parse(pageId).toLowerCase()
  const org = organisationId ? uuidSchema.parse(organisationId).toLowerCase() : null
  return z
    .array(wikiCourseTemplateSchema)
    .parse(await request('wiki_course_templates', { p_page_id: id, p_organisation_id: org }))
}

export async function readWikiCourseTemplateChoices(
  request: WikiRequest,
  pageId: string,
  organisationId?: string | null,
): Promise<WikiCourseTemplateChoice[]> {
  const id = uuidSchema.parse(pageId).toLowerCase()
  const org = organisationId ? uuidSchema.parse(organisationId).toLowerCase() : null
  return z
    .array(wikiCourseTemplateChoiceSchema)
    .parse(await request('wiki_course_template_choices', { p_page_id: id, p_organisation_id: org }))
}

export async function saveWikiPage(
  request: WikiRequest,
  access: WikiAccess,
  input: WikiSaveInput,
): Promise<WikiSaveResult> {
  if (!access.can_author) return denied()
  if ((input.status === 'published' || input.status === 'archived') && !access.can_publish_wiki) {
    return denied()
  }
  const title = input.title.replace(/^ +| +$/g, '')
  const titleLength = Array.from(title).length
  if (titleLength < 1 || titleLength > 200 || title.includes('\0')) throw new Error('wiki_title')
  const locale = wikiLocaleSchema.parse(input.locale)
  const categoryId = uuidSchema.parse(input.categoryId).toLowerCase()
  const status = wikiStatusSchema.parse(input.status)
  const content = forumDocument(input.content, false)
  const plain = forumText(content)
  if (plain.includes('\0')) throw new Error('wiki_content')
  if (status === 'published' && !plain.replace(/^ +| +$/g, '').trim()) throw new Error('wiki_content')
  if (new TextEncoder().encode(JSON.stringify(content)).length > 200_000) throw new Error('wiki_size')
  const pageId = input.id ? uuidSchema.parse(input.id).toLowerCase() : null
  const expectedVersion = pageId ? z.number().int().positive().parse(input.expectedVersion) : null
  const raw = await request('save_wiki_page', {
    p_id: pageId,
    p_title: title,
    p_locale: locale,
    p_category_id: categoryId,
    p_content: content,
    p_status: status,
    p_expected_version: expectedVersion,
  })
  return wikiSaveResultSchema.parse(raw)
}

export async function manageWikiAttachment(
  request: WikiRequest,
  input: { pageId: string; revision: number; versionId: string; remove: boolean },
): Promise<void> {
  await request('manage_wiki_attachment', {
    p_page_id: uuidSchema.parse(input.pageId).toLowerCase(),
    p_revision: z.number().int().positive().parse(input.revision),
    p_version_id: uuidSchema.parse(input.versionId).toLowerCase(),
    p_remove: Boolean(input.remove),
  })
}

export async function manageWikiCourseTemplate(
  request: WikiRequest,
  input: {
    pageId: string
    revision: number
    templateId: string
    remove: boolean
    organisationId?: string | null
  },
): Promise<void> {
  await request('manage_wiki_course_template', {
    p_page_id: uuidSchema.parse(input.pageId).toLowerCase(),
    p_revision: z.number().int().positive().parse(input.revision),
    p_template_id: uuidSchema.parse(input.templateId).toLowerCase(),
    p_remove: Boolean(input.remove),
    p_organisation_id: input.organisationId ? uuidSchema.parse(input.organisationId).toLowerCase() : null,
  })
}
