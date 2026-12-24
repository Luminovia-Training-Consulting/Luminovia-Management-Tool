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
function inlineNodeText(node: ForumNode): string {
  if (node.type === 'text') return node.text ?? ''
  if (node.type === 'hardBreak') return '\n'
  return (node.content ?? []).map(inlineNodeText).join('')
}
export function forumToText(doc: ForumNode): string {
  const blocks = doc.type === 'doc' ? (doc.content ?? []) : [doc]
  return blocks
    .map((block) => {
      if (block.type === 'heading') return `## ${inlineNodeText(block)}`
      if (block.type === 'blockquote') {
        const inner = (block.content ?? []).map(inlineNodeText).join('\n')
        return inner
          .split('\n')
          .map((line) => `> ${line}`)
          .join('\n')
      }
      if (block.type === 'bulletList' || block.type === 'orderedList') {
        return (block.content ?? [])
          .map((item, idx) =>
            block.type === 'orderedList'
              ? `${idx + 1}. ${inlineNodeText(item)}`
              : `- ${inlineNodeText(item)}`,
          )
          .join('\n')
      }
      if (block.type === 'codeBlock') return inlineNodeText(block)
      if (block.type === 'horizontalRule') return '---'
      return inlineNodeText(block)
    })
    .join('\n')
}
