import { describe, expect, it, vi } from 'vitest'
import {
  canEditWikiPage,
  canManageWikiLinks,
  hasEditableDraftRevision,
  manageWikiAttachment,
  manageWikiCourseTemplate,
  readWikiAccess,
  readWikiAttachmentAccess,
  readWikiAttachments,
  readWikiCategories,
  readWikiCourseTemplateChoices,
  readWikiCourseTemplates,
  readWikiPage,
  readWikiPageHistory,
  readWikiPages,
  resolveLegacyWikiRedirect,
  saveWikiPage,
  wikiCategoryLabel,
  wikiDocumentToText,
  wikiStatusMeta,
  wikiTextToDocument,
} from '../app/lib/wiki'
import { forumDocument } from '../app/lib/forum-document'

const pageId = '11111111-1111-4111-8111-111111111111'
const categoryId = '22222222-2222-4222-8222-222222222222'
const ownerId = '33333333-3333-4333-8333-333333333333'
const otherUserId = '44444444-4444-4444-8444-444444444444'
const attachmentId = '55555555-5555-4555-8555-555555555555'
const versionId = '66666666-6666-4666-8666-666666666666'
const templateId = '77777777-7777-4777-8777-777777777777'
const orgId = '88888888-8888-4888-8888-888888888888'
const timestamp = '2026-12-25T10:00:00+00:00'

const staffAccess = { can_author: true, can_publish_wiki: false, can_moderate_forum: false }
const managerAccess = { can_author: true, can_publish_wiki: true, can_moderate_forum: false }

const sampleSummary = {
  id: pageId,
  title: 'Leitfaden Kursabschluss',
  locale: 'de' as const,
  category_id: categoryId,
  category_label_de: 'Prozesse',
  category_label_en: 'Processes',
  owner_id: ownerId,
  owner_name: 'Anna Beispiel',
  status: 'draft' as const,
  version: 2,
  published_version: 1,
  has_draft: true,
  updated_at: timestamp,
}

const sampleDoc = forumDocument({
  type: 'doc',
  content: [
    { type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Überblick' }] },
    { type: 'paragraph', content: [{ type: 'text', text: 'Alle Schritte dokumentiert.' }] },
  ],
})

describe('Legacy wiki redirects', () => {
  it('redirects ?section=help and ?section=support to /assistance preserving extra query and hash', () => {
    expect(resolveLegacyWikiRedirect({ section: 'help', q: 'login' }, '#faq')).toEqual({
      path: '/assistance',
      query: { q: 'login' },
      hash: '#faq',
    })
    expect(resolveLegacyWikiRedirect({ section: 'support', tab: 'new' }, '')).toEqual({
      path: '/assistance',
      query: { section: 'support', tab: 'new' },
      hash: '',
    })
  })

  it('redirects ?section=forum to /chats/forum and handles array values', () => {
    expect(resolveLegacyWikiRedirect({ section: ['forum'], thread: pageId }, '#post-1')).toEqual({
      path: '/chats/forum',
      query: { thread: pageId },
      hash: '#post-1',
    })
  })

  it('leaves normal /wiki URLs untouched', () => {
    expect(resolveLegacyWikiRedirect({ page: pageId }, '')).toBeNull()
    expect(resolveLegacyWikiRedirect({}, '')).toBeNull()
    expect(resolveLegacyWikiRedirect({ section: 'other' }, '')).toBeNull()
  })
})

describe('Wiki permissions and helpers', () => {
  it('checks editing and draft-link permissions accurately', () => {
    expect(canEditWikiPage(staffAccess, ownerId, sampleSummary)).toBe(true)
    expect(canEditWikiPage(staffAccess, otherUserId, sampleSummary)).toBe(false)
    expect(canEditWikiPage(managerAccess, otherUserId, sampleSummary)).toBe(true)
    expect(canEditWikiPage({ ...staffAccess, can_author: false }, ownerId, sampleSummary)).toBe(false)

    expect(hasEditableDraftRevision(sampleSummary)).toBe(true)
    expect(hasEditableDraftRevision({ status: 'published', version: 2, published_version: 2 })).toBe(false)
    expect(hasEditableDraftRevision({ status: 'archived', version: 3, published_version: 2 })).toBe(false)

    expect(canManageWikiLinks(staffAccess, ownerId, sampleSummary)).toBe(true)
    expect(
      canManageWikiLinks(managerAccess, otherUserId, {
        ...sampleSummary,
        status: 'published',
        version: 2,
        published_version: 2,
      }),
    ).toBe(false)
  })

  it('formats status metadata and localized category labels', () => {
    expect(wikiStatusMeta('published').color).toBe('success')
    expect(wikiStatusMeta('draft').color).toBe('warning')
    expect(wikiStatusMeta('archived').color).toBe('neutral')
    expect(wikiCategoryLabel(sampleSummary, 'de')).toBe('Prozesse')
    expect(wikiCategoryLabel(sampleSummary, 'en')).toBe('Processes')
    expect(
      wikiCategoryLabel(
        {
          id: categoryId,
          kind: 'wiki',
          slug: 'prozesse',
          label_de: 'Prozesse',
          label_en: 'Processes',
          archived: false,
        },
        'en',
      ),
    ).toBe('Processes')
  })
})

describe('Wiki document conversion', () => {
  it('converts Markdown blocks into strict backend-compatible ForumNode AST', () => {
    const doc = wikiTextToDocument(
      [
        '# Titel',
        '## Abschnitt',
        '> Hinweis',
        '- Punkt A',
        '- Punkt B',
        '1. Erster',
        '2. Zweiter',
        '---',
        '```ts',
        'const x = 1',
        '```',
        'Absatztext',
      ].join('\n'),
      true,
    )
    expect(doc.type).toBe('doc')
    expect(doc.content?.map((n) => n.type)).toEqual([
      'heading',
      'heading',
      'blockquote',
      'bulletList',
      'orderedList',
      'horizontalRule',
      'codeBlock',
      'paragraph',
    ])
    expect(doc.content?.[0]?.attrs).toEqual({ level: 1 })
    expect(doc.content?.[1]?.attrs).toEqual({ level: 2 })
    expect(doc.content?.[6]?.attrs).toEqual({ language: 'ts' })
    expect(wikiDocumentToText(doc)).toContain('Punkt A')
    expect(wikiDocumentToText(doc)).toContain('const x = 1')
  })

  it('allows empty drafts, rejects empty published content, and rejects NUL bytes', () => {
    expect(wikiTextToDocument('', false)).toEqual({ type: 'doc' })
    expect(() => wikiTextToDocument('   ', true)).toThrow('wiki_content')
    expect(() => wikiTextToDocument('abc\0def', false)).toThrow('wiki_content')
  })

  it('keeps inner triple-backtick fences inside longer opening fences and closes on >= N backticks', () => {
    const inner = ['```ts', 'const x = 1', '```'].join('\n')
    const doc = wikiTextToDocument(['````markdown', inner, '````', 'Danach'].join('\n'), true)
    expect(doc.content?.map((n) => n.type)).toEqual(['codeBlock', 'paragraph'])
    expect(doc.content?.[0]?.attrs).toEqual({ language: 'markdown' })
    expect(doc.content?.[0]?.content).toEqual([{ type: 'text', text: inner }])

    const serialized = wikiDocumentToText(doc)
    expect(serialized).toContain('````markdown')
    expect(wikiTextToDocument(serialized, true)).toEqual(doc)

    const longerClose = wikiTextToDocument(['````', '```', '`````', 'Ende'].join('\n'), true)
    expect(longerClose.content?.map((n) => n.type)).toEqual(['codeBlock', 'paragraph'])
    expect(longerClose.content?.[0]?.content).toEqual([{ type: 'text', text: '```' }])
  })
})

describe('Wiki RPC wrappers and Zod validation', () => {
  it('fails closed when knowledge_access denies authoring', async () => {
    const rpc = vi.fn().mockResolvedValue({
      can_author: false,
      can_publish_wiki: true,
      can_moderate_forum: false,
    })
    await expect(readWikiAccess(rpc, ownerId)).rejects.toMatchObject({ status: 403 })
  })

  it('reads categories, pages, page detail, and sorts revision history newest-first', async () => {
    const rpc = vi
      .fn()
      .mockResolvedValueOnce([
        {
          id: categoryId,
          kind: 'wiki',
          slug: 'prozesse',
          label_de: 'Prozesse',
          label_en: 'Processes',
          archived: false,
        },
      ])
      .mockResolvedValueOnce([sampleSummary])
      .mockResolvedValueOnce({ ...sampleSummary, content: sampleDoc })
      .mockResolvedValueOnce([
        {
          version: 1,
          title: 'Initial',
          locale: 'de',
          editor_name: 'Anna',
          created_at: timestamp,
          published: true,
          content: sampleDoc,
        },
        {
          version: 2,
          title: 'Updated',
          locale: 'de',
          editor_name: 'Anna',
          created_at: timestamp,
          published: false,
          content: sampleDoc,
        },
      ])

    const cats = await readWikiCategories(rpc, ownerId)
    expect(cats).toHaveLength(1)
    expect(rpc).toHaveBeenNthCalledWith(1, 'knowledge_categories', { p_kind: 'wiki' })

    const list = await readWikiPages(rpc, { search: ' Leitfaden ', locale: 'de', includeArchived: true })
    expect(list).toHaveLength(1)
    expect(rpc).toHaveBeenNthCalledWith(2, 'wiki_pages_list', {
      p_search: 'Leitfaden',
      p_locale: 'de',
      p_category_id: null,
      p_include_archived: true,
    })

    const detail = await readWikiPage(rpc, pageId)
    expect(detail.content.type).toBe('doc')

    const history = await readWikiPageHistory(rpc, pageId)
    expect(history.map((rev) => rev.version)).toEqual([2, 1])
  })

  it('rejects mismatched wiki_page id responses', async () => {
    const rpc = vi.fn().mockResolvedValue({ ...sampleSummary, id: otherUserId, content: sampleDoc })
    await expect(readWikiPage(rpc, pageId)).rejects.toMatchObject({ status: 403 })
  })

  it('calls attachment and course template RPCs with exact backend argument names', async () => {
    const rpc = vi
      .fn()
      .mockResolvedValueOnce([{ id: attachmentId, version_id: versionId, name: 'handbuch.pdf' }])
      .mockResolvedValueOnce({
        id: attachmentId,
        version_id: versionId,
        name: 'handbuch.pdf',
        mime_type: 'application/pdf',
        sha256: 'a'.repeat(64),
      })
      .mockResolvedValueOnce([{ template_id: templateId, title: 'Python Basics', archived: false }])
      .mockResolvedValueOnce([{ id: templateId, title: 'Python Basics' }])
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce(null)

    expect(await readWikiAttachments(rpc, pageId)).toEqual([
      { id: attachmentId, version_id: versionId, name: 'handbuch.pdf' },
    ])
    expect(rpc).toHaveBeenNthCalledWith(1, 'wiki_attachments', { p_page_id: pageId })

    expect((await readWikiAttachmentAccess(rpc, attachmentId)).name).toBe('handbuch.pdf')
    expect(rpc).toHaveBeenNthCalledWith(2, 'wiki_attachment_access', { p_id: attachmentId })

    expect(await readWikiCourseTemplates(rpc, pageId, orgId)).toHaveLength(1)
    expect(rpc).toHaveBeenNthCalledWith(3, 'wiki_course_templates', {
      p_page_id: pageId,
      p_organisation_id: orgId,
    })

    expect(await readWikiCourseTemplateChoices(rpc, pageId)).toEqual([
      { id: templateId, title: 'Python Basics' },
    ])
    expect(rpc).toHaveBeenNthCalledWith(4, 'wiki_course_template_choices', {
      p_page_id: pageId,
      p_organisation_id: null,
    })

    await manageWikiAttachment(rpc, { pageId, revision: 2, versionId, remove: false })
    expect(rpc).toHaveBeenNthCalledWith(5, 'manage_wiki_attachment', {
      p_page_id: pageId,
      p_revision: 2,
      p_version_id: versionId,
      p_remove: false,
    })

    await manageWikiCourseTemplate(rpc, {
      pageId,
      revision: 2,
      templateId,
      remove: true,
      organisationId: null,
    })
    expect(rpc).toHaveBeenNthCalledWith(6, 'manage_wiki_course_template', {
      p_page_id: pageId,
      p_revision: 2,
      p_template_id: templateId,
      p_remove: true,
      p_organisation_id: null,
    })
  })

  it('enforces create/update version rules and manager-only publish/archive in saveWikiPage', async () => {
    const rpc = vi
      .fn()
      .mockResolvedValueOnce({ page_id: pageId, version: 1, published_version: null })
      .mockResolvedValueOnce({ page_id: pageId, version: 2, published_version: 2 })

    const created = await saveWikiPage(rpc, staffAccess, {
      id: null,
      title: '  Neue Seite  ',
      locale: 'de',
      categoryId,
      content: { type: 'doc' },
      status: 'draft',
    })
    expect(created).toEqual({ page_id: pageId, version: 1, published_version: null })
    expect(rpc).toHaveBeenNthCalledWith(1, 'save_wiki_page', {
      p_id: null,
      p_title: 'Neue Seite',
      p_locale: 'de',
      p_category_id: categoryId,
      p_content: { type: 'doc' },
      p_status: 'draft',
      p_expected_version: null,
    })

    await expect(
      saveWikiPage(rpc, staffAccess, {
        id: pageId,
        expectedVersion: 1,
        title: 'Publizieren',
        locale: 'de',
        categoryId,
        content: sampleDoc,
        status: 'published',
      }),
    ).rejects.toMatchObject({ status: 403 })

    await expect(
      saveWikiPage(rpc, managerAccess, {
        id: pageId,
        expectedVersion: 1,
        title: 'Leer publizieren',
        locale: 'de',
        categoryId,
        content: { type: 'doc' },
        status: 'published',
      }),
    ).rejects.toThrow('wiki_content')

    const published = await saveWikiPage(rpc, managerAccess, {
      id: pageId,
      expectedVersion: 1,
      title: 'Veröffentlicht',
      locale: 'de',
      categoryId,
      content: sampleDoc,
      status: 'published',
    })
    expect(published.published_version).toBe(2)
    expect(rpc).toHaveBeenNthCalledWith(2, 'save_wiki_page', {
      p_id: pageId,
      p_title: 'Veröffentlicht',
      p_locale: 'de',
      p_category_id: categoryId,
      p_content: sampleDoc,
      p_status: 'published',
      p_expected_version: 1,
    })
  })
})
