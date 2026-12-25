import { z } from 'zod'
const kinds = [
  'doc',
  'paragraph',
  'text',
  'heading',
  'bulletList',
  'orderedList',
  'listItem',
  'blockquote',
  'codeBlock',
  'hardBreak',
  'horizontalRule',
] as const
const mark = z.object({
  type: z.enum(['bold', 'italic', 'underline', 'strike', 'code', 'link']),
  attrs: z.record(z.string(), z.unknown()).optional(),
})
export type ForumNode = {
  type: (typeof kinds)[number]
  attrs?: Record<string, unknown>
  text?: string
  marks?: z.infer<typeof mark>[]
  content?: ForumNode[]
}
export function forumLink(value: unknown) {
  if (
    typeof value !== 'string' ||
    value.length > 2000 ||
    /[\s\\\p{Cc}]/u.test(value) ||
    !/^(https?:\/\/|mailto:|\/(?!\/))/i.test(value)
  )
    return null
  try {
    new URL(value, 'https://portal.invalid')
    return value
  } catch {
    return null
  }
}
const part = z.object({
  type: z.enum(kinds),
  text: z.string().optional(),
  attrs: z.record(z.string(), z.unknown()).optional(),
  marks: z.array(mark).max(6).optional(),
  content: z.array(z.unknown()).max(1500).optional(),
})
export function forumDocument(value: unknown, write = false) {
  let count = 0,
    length = 0
  function visit(raw: unknown, depth: number): ForumNode {
    if (++count > 1500 || depth > 16) throw new Error('forum_size')
    const { content, ...node } = part.parse(raw)
    if ((node.type === 'doc') !== (depth === 0) || (node.type === 'text') !== (typeof node.text === 'string'))
      throw new Error('forum_content')
    length += node.text?.length ?? 0
    if (length > 40000) throw new Error('forum_size')
    return { ...node, ...(content ? { content: content.map((child) => visit(child, depth + 1)) } : {}) }
  }
  const doc = visit(value, 0)
  if (write && (!forumText(doc).trim() || new TextEncoder().encode(JSON.stringify(doc)).length > 200000))
    throw new Error('forum_content')
  return doc
}
export function forumText(node: ForumNode): string {
  return (
    node.text ??
    (node.type === 'hardBreak'
      ? '\n'
      : (node.content ?? [])
          .map(forumText)
          .join(node.type === 'paragraph' || node.type === 'heading' ? '' : '\n'))
  )
}
export function forumMessage(message: string, quote = '') {
  const paragraph = (text: string) => ({ type: 'paragraph', content: text ? [{ type: 'text', text }] : [] })
  if (!message.trim()) throw new Error('forum_content')
  return forumDocument(
    {
      type: 'doc',
      content: [
        ...(quote ? [{ type: 'blockquote', content: [paragraph(quote)] }] : []),
        ...message
          .trim()
          .split(/\r?\n/)
          .map((line) => {
            if (line.startsWith('## '))
              return { ...paragraph(line.slice(3)), type: 'heading', attrs: { level: 2 } }
            if (line.startsWith('> ')) return { type: 'blockquote', content: [paragraph(line.slice(2))] }
            return paragraph(line)
          }),
      ],
    },
    true,
  )
}
export function forumSegments(node: ForumNode): ForumNode[] {
  return node.type === 'text' ? [node] : (node.content ?? []).flatMap(forumSegments)
}
const MARK_ORDER = {
  code: 0,
  underline: 1,
  strike: 2,
  italic: 3,
  bold: 4,
  link: 5,
} as const

function wrapInlineCode(text: string): string {
  const matches = text.match(/`+/g)
  const maxLen = matches ? Math.max(...matches.map((part) => part.length)) : 0
  const fence = '`'.repeat(maxLen + 1)
  const needsSpace = text.startsWith('`') || text.endsWith('`')
  return needsSpace ? `${fence} ${text} ${fence}` : `${fence}${text}${fence}`
}

function rawNodeText(node: ForumNode): string {
  if (node.type === 'text') return node.text ?? ''
  if (node.type === 'hardBreak') return '\n'
  return (node.content ?? []).map(rawNodeText).join('')
}

function inlineNodeText(node: ForumNode): string {
  if (node.type === 'text') {
    let out = node.text ?? ''
    if (!out || !node.marks?.length) return out
    const ordered = [...node.marks].sort((a, b) => MARK_ORDER[a.type] - MARK_ORDER[b.type])
    for (const item of ordered) {
      switch (item.type) {
        case 'code':
          out = wrapInlineCode(out)
          break
        case 'bold':
          out = `**${out}**`
          break
        case 'italic':
          out = `*${out}*`
          break
        case 'strike':
          out = `~~${out}~~`
          break
        case 'underline':
          out = `__${out}__`
          break
        case 'link': {
          const href = forumLink(item.attrs?.href)
          if (href) out = `[${out}](${href})`
          break
        }
      }
    }
    return out
  }
  if (node.type === 'hardBreak') return '\n'
  return (node.content ?? []).map(inlineNodeText).join('')
}

function listItemText(item: ForumNode): string {
  return item.type === 'listItem' ? (item.content ?? []).map(forumToText).join('\n') : forumToText(item)
}

export function forumToText(doc: ForumNode): string {
  const blocks = doc.type === 'doc' ? (doc.content ?? []) : [doc]
  return blocks
    .map((block) => {
      if (block.type === 'heading') {
        const rawLevel = typeof block.attrs?.level === 'number' ? Math.trunc(block.attrs.level) : 2
        const level = Math.min(3, Math.max(1, Number.isFinite(rawLevel) ? rawLevel : 2))
        return `${'#'.repeat(level)} ${inlineNodeText(block)}`
      }
      if (block.type === 'blockquote') {
        const inner = (block.content ?? []).map(forumToText).join('\n')
        return inner
          .split('\n')
          .map((line) => `> ${line}`)
          .join('\n')
      }
      if (block.type === 'bulletList' || block.type === 'orderedList') {
        return (block.content ?? [])
          .map((item, idx) => {
            const prefix = block.type === 'orderedList' ? `${idx + 1}. ` : '- '
            return listItemText(item)
              .split('\n')
              .map((line, lineIdx) => (lineIdx === 0 ? `${prefix}${line}` : `  ${line}`))
              .join('\n')
          })
          .join('\n')
      }
      if (block.type === 'listItem') {
        return listItemText(block)
      }
      if (block.type === 'codeBlock') {
        const rawLang = block.attrs?.language
        const lang = typeof rawLang === 'string' && /^[a-zA-Z0-9_+-]{1,30}$/.test(rawLang) ? rawLang : ''
        const code = (block.content ?? []).map(rawNodeText).join('')
        const matches = code.match(/^`{3,}/gm)
        const maxLen = matches ? Math.max(...matches.map((part) => part.length)) : 2
        const fence = '`'.repeat(Math.max(3, maxLen + 1))
        return code ? `${fence}${lang}\n${code}\n${fence}` : `${fence}${lang}\n${fence}`
      }
      if (block.type === 'horizontalRule') return '---'
      return inlineNodeText(block)
    })
    .join('\n')
}
