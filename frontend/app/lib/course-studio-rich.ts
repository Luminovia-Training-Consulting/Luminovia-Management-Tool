import type { Curriculum, Lesson } from './course-studio'
import type { DripScheduleRule } from './lms-advanced'
import { safeRandomUuid } from './random-uuid'

export type BlockKind = 'note' | 'practice' | 'checklist'
export type AdvancedBlockKind = BlockKind | 'video' | 'callout'
export type LessonBlock = NonNullable<Lesson['blocks']>[number]
export type FormatAction = 'bold' | 'italic' | 'heading' | 'list' | 'code' | 'link'

export interface AdvancedLessonBlock {
  id: string
  kind: 'video' | 'callout'
  title: string
  text: string
  url?: string
  duration_seconds?: number | null
}

export interface LessonAdvancedMetadata {
  blocks: AdvancedLessonBlock[]
  drip?: DripScheduleRule
}

export type { DripScheduleRule }

export const blockKindLabels: Record<BlockKind, string> = {
  note: 'Hinweis',
  practice: 'Übung',
  checklist: 'Checkliste',
}

export const advancedBlockKindLabels: Record<AdvancedBlockKind, string> = {
  ...blockKindLabels,
  video: 'Video',
  callout: 'Hervorhebung',
}

export const maxLessonBlocks = 12
export const maxLessonMaterials = 12

export function createAdvancedLessonBlock(kind: 'video' | 'callout'): AdvancedLessonBlock {
  const base: AdvancedLessonBlock = {
    id: safeRandomUuid().toLowerCase(),
    kind,
    title: advancedBlockKindLabels[kind],
    text: '',
  }
  if (kind === 'video') {
    base.url = ''
    base.duration_seconds = null
  }
  return base
}

export function createLessonBlock(kind: BlockKind): LessonBlock {
  const base: LessonBlock = {
    id: safeRandomUuid().toLowerCase(),
    kind,
    title: blockKindLabels[kind],
    text: '',
  }
  if (kind === 'practice') base.answer = ''
  return base
}

export function normalizeBlockKind(block: LessonBlock, kind: BlockKind): LessonBlock {
  if (kind === 'practice') {
    return { id: block.id, kind, title: block.title, text: block.text, answer: block.answer ?? '' }
  }
  return { id: block.id, kind, title: block.title, text: block.text }
}

export function safeLinkHref(raw: string): string | null {
  const href = raw.trim()
  if (!href) return null
  if (
    [...href].some((ch) => {
      const code = ch.charCodeAt(0)
      return code <= 0x1f || code === 0x7f || /\s/.test(ch) || ch === '\\'
    })
  ) {
    return null
  }
  const lower = href.toLowerCase()
  if (
    lower.startsWith('https://') ||
    lower.startsWith('http://') ||
    (lower.startsWith('mailto:') && lower.length > 7) ||
    (lower.startsWith('/') && !lower.startsWith('//'))
  ) {
    return href
  }
  return null
}

type DocMark =
  | { type: 'bold' | 'italic' | 'code' }
  | { type: 'link'; attrs: { href: string; target?: '_blank'; rel?: 'noopener noreferrer' } }

type DocNode = Record<string, unknown>

function parseInlineMarks(input: string): DocNode[] {
  const nodes: DocNode[] = []
  const tokenPattern = /(\*\*([^*]+)\*\*|\*([^*\n]+)\*|`([^`\n]+)`|\[([^\]\n]+)\]\(([^)\s]+)\))/g
  let lastIndex = 0
  for (const match of input.matchAll(tokenPattern)) {
    const index = match.index ?? 0
    if (index > lastIndex) {
      nodes.push({ type: 'text', text: input.slice(lastIndex, index) })
    }
    if (match[2] !== undefined) {
      nodes.push({ type: 'text', text: match[2], marks: [{ type: 'bold' }] })
    } else if (match[3] !== undefined) {
      nodes.push({ type: 'text', text: match[3], marks: [{ type: 'italic' }] })
    } else if (match[4] !== undefined) {
      nodes.push({ type: 'text', text: match[4], marks: [{ type: 'code' }] })
    } else if (match[5] !== undefined && match[6] !== undefined) {
      const href = safeLinkHref(match[6])
      if (href) {
        nodes.push({
          type: 'text',
          text: match[5],
          marks: [{ type: 'link', attrs: { href, target: '_blank', rel: 'noopener noreferrer' } }],
        })
      } else {
        nodes.push({ type: 'text', text: match[0] })
      }
    }
    lastIndex = index + match[0].length
  }
  if (lastIndex < input.length) {
    nodes.push({ type: 'text', text: input.slice(lastIndex) })
  }
  return nodes
}

export function markdownToRichDoc(input: string): Lesson['body'] {
  const lines = input.split('\n')
  const content: DocNode[] = []
  let listItems: DocNode[] = []
  let inCode = false
  let codeLines: string[] = []

  const flushList = () => {
    if (!listItems.length) return
    content.push({ type: 'bulletList', content: listItems })
    listItems = []
  }

  for (const line of lines) {
    if (line.trim() === '```') {
      if (inCode) {
        const text = codeLines.join('\n')
        content.push(text ? { type: 'codeBlock', content: [{ type: 'text', text }] } : { type: 'codeBlock' })
        codeLines = []
        inCode = false
      } else {
        flushList()
        inCode = true
      }
      continue
    }
    if (inCode) {
      codeLines.push(line)
      continue
    }
    const headingMatch = /^(#{1,3})\s+(.*)$/.exec(line)
    if (headingMatch) {
      flushList()
      const level = headingMatch[1]!.length
      const inline = parseInlineMarks(headingMatch[2]!)
      content.push(
        inline.length
          ? { type: 'heading', attrs: { level }, content: inline }
          : { type: 'heading', attrs: { level } },
      )
      continue
    }
    const listMatch = /^-\s+(.*)$/.exec(line)
    if (listMatch) {
      const inline = parseInlineMarks(listMatch[1]!)
      listItems.push({
        type: 'listItem',
        content: [inline.length ? { type: 'paragraph', content: inline } : { type: 'paragraph' }],
      })
      continue
    }
    flushList()
    if (!line) {
      content.push({ type: 'paragraph' })
      continue
    }
    const inline = parseInlineMarks(line)
    content.push(inline.length ? { type: 'paragraph', content: inline } : { type: 'paragraph' })
  }
  if (inCode) {
    const text = codeLines.join('\n')
    content.push(text ? { type: 'codeBlock', content: [{ type: 'text', text }] } : { type: 'codeBlock' })
  }
  flushList()
  return { type: 'doc', content }
}

function isSupportedMarks(marks: unknown): marks is DocMark[] {
  if (!Array.isArray(marks)) return false
  return marks.every((raw) => {
    if (!raw || typeof raw !== 'object') return false
    const mark = raw as Record<string, unknown>
    if (mark.type === 'bold' || mark.type === 'italic' || mark.type === 'code') {
      return mark.attrs === undefined
    }
    if (mark.type === 'link' && mark.attrs && typeof mark.attrs === 'object') {
      const attrs = mark.attrs as Record<string, unknown>
      return typeof attrs.href === 'string' && safeLinkHref(attrs.href) !== null
    }
    return false
  })
}

function isSupportedInline(nodes: unknown): boolean {
  if (nodes === undefined) return true
  if (!Array.isArray(nodes)) return false
  return nodes.every((raw) => {
    if (!raw || typeof raw !== 'object') return false
    const node = raw as Record<string, unknown>
    if (node.type !== 'text' || typeof node.text !== 'string') return false
    if (node.marks !== undefined && !isSupportedMarks(node.marks)) return false
    return true
  })
}

export function editableRichLesson(body: Lesson['body']): boolean {
  return body.content.every((raw) => {
    if (!raw || typeof raw !== 'object') return false
    const node = raw as Record<string, unknown>
    if (node.type === 'paragraph') return isSupportedInline(node.content)
    if (node.type === 'heading') {
      const attrs = node.attrs as Record<string, unknown> | undefined
      const level = Number(attrs?.level)
      return Number.isInteger(level) && level >= 1 && level <= 3 && isSupportedInline(node.content)
    }
    if (node.type === 'codeBlock') {
      if (node.attrs !== undefined) return false
      return isSupportedInline(node.content)
    }
    if (node.type === 'bulletList' && Array.isArray(node.content)) {
      return node.content.every((itemRaw) => {
        if (!itemRaw || typeof itemRaw !== 'object') return false
        const item = itemRaw as Record<string, unknown>
        if (item.type !== 'listItem' || !Array.isArray(item.content) || item.content.length !== 1) {
          return false
        }
        const first = item.content[0] as Record<string, unknown>
        return first?.type === 'paragraph' && isSupportedInline(first.content)
      })
    }
    return false
  })
}

function renderInlineMarkdown(nodes: unknown): string {
  if (!Array.isArray(nodes)) return ''
  return nodes
    .map((raw) => {
      const node = raw as { type?: string; text?: string; marks?: DocMark[] }
      let text = node.text ?? ''
      for (const mark of node.marks ?? []) {
        if (mark.type === 'bold') text = `**${text}**`
        else if (mark.type === 'italic') text = `*${text}*`
        else if (mark.type === 'code') text = `\`${text}\``
        else if (mark.type === 'link') text = `[${text}](${mark.attrs.href})`
      }
      return text
    })
    .join('')
}

export function richDocToMarkdown(body: Lesson['body']): string {
  const out: string[] = []
  for (const raw of body.content) {
    const node = raw as Record<string, unknown>
    if (node.type === 'paragraph') {
      out.push(renderInlineMarkdown(node.content))
    } else if (node.type === 'heading') {
      const attrs = node.attrs as Record<string, unknown> | undefined
      const level = Math.min(3, Math.max(1, Number(attrs?.level ?? 2)))
      out.push(`${'#'.repeat(level)} ${renderInlineMarkdown(node.content)}`)
    } else if (node.type === 'codeBlock') {
      const bodyText = Array.isArray(node.content)
        ? node.content.map((item) => String((item as { text?: string }).text ?? '')).join('')
        : ''
      out.push(`\`\`\`\n${bodyText}\n\`\`\``)
    } else if (node.type === 'bulletList' && Array.isArray(node.content)) {
      for (const itemRaw of node.content) {
        const item = itemRaw as { content?: Array<{ content?: unknown }> }
        out.push(`- ${renderInlineMarkdown(item.content?.[0]?.content)}`)
      }
    }
  }
  return out.join('\n')
}

export function applyMarkdownFormat(
  source: string,
  selectionStart: number,
  selectionEnd: number,
  action: FormatAction,
  linkHref?: string,
): { text: string; start: number; end: number } {
  const start = Math.max(0, Math.min(selectionStart, source.length))
  const end = Math.max(start, Math.min(selectionEnd, source.length))
  const selected = source.slice(start, end)
  const before = source.slice(0, start)
  const after = source.slice(end)

  if (action === 'bold') {
    const inner = selected || 'Fett'
    const inserted = `**${inner}**`
    return { text: `${before}${inserted}${after}`, start: start + 2, end: start + 2 + inner.length }
  }
  if (action === 'italic') {
    const inner = selected || 'Kursiv'
    const inserted = `*${inner}*`
    return { text: `${before}${inserted}${after}`, start: start + 1, end: start + 1 + inner.length }
  }
  if (action === 'code') {
    if (selected.includes('\n')) {
      const inserted = `\`\`\`\n${selected}\n\`\`\``
      return {
        text: `${before}${inserted}${after}`,
        start: start + 4,
        end: start + 4 + selected.length,
      }
    }
    const inner = selected || 'code'
    const inserted = `\`${inner}\``
    return { text: `${before}${inserted}${after}`, start: start + 1, end: start + 1 + inner.length }
  }
  if (action === 'link') {
    const safe = safeLinkHref(linkHref ?? '')
    if (!safe) return { text: source, start, end }
    const label = selected || 'Linktext'
    const inserted = `[${label}](${safe})`
    return { text: `${before}${inserted}${after}`, start: start + 1, end: start + 1 + label.length }
  }
  const prefix = action === 'heading' ? '## ' : '- '
  const target = selected || (action === 'heading' ? 'Überschrift' : 'Listenpunkt')
  const prefixed = target
    .split('\n')
    .map((line) => (line.startsWith(prefix) ? line : `${prefix}${line}`))
    .join('\n')
  const needsLeadBreak = before.length > 0 && !before.endsWith('\n')
  const lead = needsLeadBreak ? '\n' : ''
  return {
    text: `${before}${lead}${prefixed}${after}`,
    start: start + lead.length,
    end: start + lead.length + prefixed.length,
  }
}

export function cloneCurriculum(value: Curriculum): Curriculum {
  return JSON.parse(JSON.stringify(value)) as Curriculum
}

export function resolveCurriculumSelection(
  next: Curriculum,
  prevModuleId: string | undefined,
  prevLessonId: string | undefined,
  fallbackModuleIndex: string,
  fallbackLessonIndex: string,
): { moduleIndex: string; lessonIndex: string } {
  const modIdx = prevModuleId ? next.modules.findIndex((m) => m.id === prevModuleId) : -1
  const resolvedMod =
    modIdx >= 0 ? modIdx : Math.min(Number(fallbackModuleIndex) || 0, Math.max(0, next.modules.length - 1))
  const mod = next.modules[resolvedMod]
  const lesIdx = mod && prevLessonId ? mod.lessons.findIndex((l) => l.id === prevLessonId) : -1
  const resolvedLes = mod
    ? lesIdx >= 0
      ? lesIdx
      : Math.min(Number(fallbackLessonIndex) || 0, Math.max(0, mod.lessons.length - 1))
    : 0
  return { moduleIndex: String(resolvedMod), lessonIndex: String(resolvedLes) }
}

export function setLessonOptional<K extends 'blocks' | 'advanced_blocks' | 'drip' | 'material_ids'>(
  target: Lesson | undefined,
  key: K,
  value: Lesson[K],
): void {
  if (!target) return
  if (Array.isArray(value) ? value.length > 0 : Boolean(value)) target[key] = value
  else delete target[key]
}

export function parseOptionalInt(raw: unknown): number | null {
  const text = raw == null ? '' : String(raw).trim()
  if (!text) return null
  const parsed = Number(text)
  return Number.isFinite(parsed) ? Math.trunc(parsed) : null
}

export function cleanDripScheduleRule(merged: DripScheduleRule): DripScheduleRule | undefined {
  const hasDate = Boolean(merged.unlock_at)
  const hasDays = typeof merged.days_after_enrolment === 'number' && merged.days_after_enrolment > 0
  const hasPrereq = Boolean(merged.prerequisite_lesson_id)
  if (!hasDate && !hasDays && !hasPrereq) return undefined
  return {
    ...(hasDate ? { unlock_at: merged.unlock_at } : {}),
    ...(hasDays ? { days_after_enrolment: merged.days_after_enrolment } : {}),
    ...(hasPrereq ? { prerequisite_lesson_id: merged.prerequisite_lesson_id } : {}),
  }
}
