// @vitest-environment happy-dom
import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import CourseStudioEditor from '../app/components/organisms/CourseStudioEditor.vue'
import { curriculum, type Studio } from '../app/lib/course-studio'
import {
  applyMarkdownFormat,
  createLessonBlock,
  editableRichLesson,
  markdownToRichDoc,
  normalizeBlockKind,
  richDocToMarkdown,
  safeLinkHref,
} from '../app/lib/course-studio-rich'
import type { CourseWorkspace } from '../app/lib/course-workspace'

const runId = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const modId = '11111111-1111-4111-8111-111111111111'
const lessonId = '22222222-2222-4222-8222-222222222222'
const matId = '33333333-3333-4333-8333-333333333333'

describe('course-studio-rich helpers', () => {
  it('round-trips supported markdown formatting into valid ProseMirror doc nodes', () => {
    const md =
      '## Intro\nHallo **Welt** und *Kurs* mit `code` und [Doku](https://example.org)\n- Punkt 1\n- Punkt 2\n```\nconst x = 1\n```'
    const doc = markdownToRichDoc(md)
    expect(editableRichLesson(doc)).toBe(true)
    expect(richDocToMarkdown(doc)).toBe(md)
    expect(
      curriculum.safeParse({
        modules: [
          {
            id: modId,
            title: 'Modul',
            description: '',
            lessons: [{ id: lessonId, title: 'Lektion', objectives: '', duration_minutes: 30, body: doc }],
          },
        ],
      }).success,
    ).toBe(true)
  })

  it('rejects unsupported doc nodes and unsafe link URLs', () => {
    expect(safeLinkHref('javascript:alert(1)')).toBeNull()
    expect(safeLinkHref('//evil.example')).toBeNull()
    expect(safeLinkHref('https://example.org/ok')).toBe('https://example.org/ok')
    expect(safeLinkHref('/relative/path')).toBe('/relative/path')
    expect(
      editableRichLesson({
        type: 'doc',
        content: [{ type: 'orderedList', content: [] }],
      }),
    ).toBe(false)
    expect(
      editableRichLesson({
        type: 'doc',
        content: [
          {
            type: 'paragraph',
            content: [
              { type: 'text', text: 'bad', marks: [{ type: 'link', attrs: { href: 'javascript:1' } }] },
            ],
          },
        ],
      }),
    ).toBe(false)
  })

  it('applies toolbar formatting actions safely around selection ranges', () => {
    expect(applyMarkdownFormat('Hallo Welt', 6, 10, 'bold').text).toBe('Hallo **Welt**')
    expect(applyMarkdownFormat('Hallo Welt', 6, 10, 'italic').text).toBe('Hallo *Welt*')
    expect(applyMarkdownFormat('Hallo Welt', 6, 10, 'code').text).toBe('Hallo `Welt`')
    expect(applyMarkdownFormat('a\nb', 0, 3, 'code').text).toBe('```\na\nb\n```')
    expect(applyMarkdownFormat('Titel', 0, 5, 'heading').text).toBe('## Titel')
    expect(applyMarkdownFormat('Eintrag', 0, 7, 'list').text).toBe('- Eintrag')
    expect(applyMarkdownFormat('Link', 0, 4, 'link', 'https://example.org').text).toBe(
      '[Link](https://example.org)',
    )
    expect(applyMarkdownFormat('Link', 0, 4, 'link', 'javascript:alert(1)').text).toBe('Link')
  })

  it('creates structured blocks and strips answer when switching away from practice', () => {
    const practice = createLessonBlock('practice')
    expect(practice.kind).toBe('practice')
    expect(practice.answer).toBe('')
    const withAnswer = { ...practice, answer: 'Muster' }
    const asNote = normalizeBlockKind(withAnswer, 'note')
    expect(asNote.kind).toBe('note')
    expect('answer' in asNote).toBe(false)
    const backToPractice = normalizeBlockKind(asNote, 'practice')
    expect(backToPractice.answer).toBe('')
  })

  it('supports toolbar formatting, structured blocks add/reorder/remove, and material display in CourseStudioEditor', async () => {
    const room = {
      id: runId,
      academy: true,
      writable: true,
      lms: true,
      access: {
        lms_enabled: true,
        manager: true,
        teacher: false,
        staff: true,
        client: false,
        learner: false,
      },
      resources: [
        {
          id: matId,
          name: 'Skript.pdf',
          version_id: lessonId,
          version: 1,
          sha256: null,
          audience: 'all',
          category: 'material',
          can_remove: false,
          acknowledged: false,
          ownership_kind: 'staff',
        },
      ],
      preparation: [],
      sessions: [],
      registerSessions: [],
      contacts: [],
    } as unknown as CourseWorkspace

    const studio: Studio = {
      can_edit: true,
      published_version: 1,
      published_content: {
        modules: [
          {
            id: modId,
            title: 'Modul 1',
            description: '',
            lessons: [
              {
                id: lessonId,
                title: 'Lektion 1',
                duration_minutes: 30,
                objectives: '',
                body: {
                  type: 'doc',
                  content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Hallo' }] }],
                },
                material_ids: [matId],
              },
            ],
          },
        ],
      },
      published_at: '2026-12-01T10:00:00Z',
      draft_version: 2,
      draft_base_version: 1,
      draft_content: null,
      review: null,
      versions: [],
    }

    const view = mount(CourseStudioEditor, { props: { room, data: studio } })
    await flushPromises()
    expect(view.text()).toContain('Skript.pdf')
    expect(view.text()).toContain('Lernblöcke (0 / 12)')

    const boldBtn = view.find('button[aria-label="Fett"]')
    await boldBtn.trigger('click')
    await flushPromises()

    const addNoteBtn = view.findAll('button').find((b) => b.text().trim() === 'Hinweis')
    const addPracticeBtn = view.findAll('button').find((b) => b.text().trim() === 'Übung')
    expect(addNoteBtn).toBeDefined()
    expect(addPracticeBtn).toBeDefined()
    await addNoteBtn!.trigger('click')
    await addPracticeBtn!.trigger('click')
    await flushPromises()
    expect(view.text()).toContain('Lernblöcke (2 / 12)')
    expect(view.text()).toContain('Musterlösung')

    const moveUpButtons = view.findAll('button[aria-label="Block nach oben"]')
    expect(moveUpButtons).toHaveLength(2)
    await moveUpButtons[1]!.trigger('click')
    await flushPromises()

    const saveBtn = view.findAll('button').find((b) => b.text().includes('Entwurf speichern'))
    expect(saveBtn).toBeDefined()
    await saveBtn!.trigger('click')
    const emitted = view.emitted('change')?.[0]?.[0] as {
      kind: string
      content: {
        modules: Array<{
          lessons: Array<{
            blocks?: Array<{ kind: string }>
            material_ids?: string[]
            body: { content: unknown[] }
          }>
        }>
      }
    }
    expect(emitted.kind).toBe('save_draft')
    const savedLesson = emitted.content.modules[0]!.lessons[0]!
    expect(savedLesson.blocks?.map((b) => b.kind)).toEqual(['practice', 'note'])
    expect(savedLesson.material_ids).toEqual([matId])
    expect(JSON.stringify(savedLesson.body)).toContain('bold')
    view.unmount()
  })

  it('validates and round-trips advanced_blocks and drip rules including 0/null duration handling', async () => {
    const videoBlockId = '44444444-4444-4444-8444-444444444444'
    const calloutBlockId = '55555555-5555-4555-8555-555555555555'
    const validCurriculum = {
      modules: [
        {
          id: modId,
          title: 'Modul',
          description: '',
          lessons: [
            {
              id: lessonId,
              title: 'Lektion',
              objectives: '',
              duration_minutes: 15,
              body: { type: 'doc' as const, content: [] },
              advanced_blocks: [
                {
                  id: videoBlockId,
                  kind: 'video' as const,
                  title: 'Intro Video',
                  text: 'Beschreibung',
                  url: 'https://cdn.example.org/intro.mp4',
                  duration_seconds: 0,
                },
                {
                  id: calloutBlockId,
                  kind: 'callout' as const,
                  title: 'Wichtig',
                  text: 'Merksatz',
                },
              ],
              drip: {
                unlock_at: '2027-01-10',
                days_after_enrolment: 7,
              },
            },
          ],
        },
      ],
    }
    expect(curriculum.safeParse(validCurriculum).success).toBe(true)

    const badVideo = structuredClone(validCurriculum)
    badVideo.modules[0]!.lessons[0]!.advanced_blocks[0]!.url = 'javascript:alert(1)'
    expect(curriculum.safeParse(badVideo).success).toBe(false)

    const dupBlock = structuredClone(validCurriculum)
    dupBlock.modules[0]!.lessons[0]!.advanced_blocks[1]!.id = videoBlockId
    expect(curriculum.safeParse(dupBlock).success).toBe(false)

    const { default: CourseStudioBlocksEditor } =
      await import('../app/components/organisms/CourseStudioBlocksEditor.vue')
    const blocksView = mount(CourseStudioBlocksEditor, {
      props: {
        lessonId,
        resources: [],
        advancedBlocks: [
          {
            id: videoBlockId,
            kind: 'video',
            title: 'Null Dauer',
            text: '',
            url: '',
            duration_seconds: null,
          },
          {
            id: calloutBlockId,
            kind: 'video',
            title: 'Null Zahl',
            text: '',
            url: '',
            duration_seconds: 0,
          },
        ],
      },
    })
    await flushPromises()
    const numberInputs = blocksView.findAll('input[type="number"]')
    expect((numberInputs[0]!.element as HTMLInputElement).value).toBe('')
    expect((numberInputs[1]!.element as HTMLInputElement).value).toBe('0')
    blocksView.unmount()

    const { default: CourseStudioPreview } =
      await import('../app/components/organisms/CourseStudioPreview.vue')
    const preview = mount(CourseStudioPreview, {
      attachTo: document.body,
      props: {
        open: true,
        lesson: validCurriculum.modules[0]!.lessons[0]!,
      },
    })
    await flushPromises()
    expect(document.body.textContent).toContain('Intro Video')
    expect(document.body.textContent).toContain('Merksatz')
    expect(document.body.textContent).toContain('Freigabe am')
    preview.unmount()
  })
})
