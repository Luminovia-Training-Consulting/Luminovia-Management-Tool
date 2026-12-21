<script lang="ts">
import { defineComponent, h, type VNode, type PropType } from 'vue'
import { forumLink, type ForumNode } from '~/lib/forum-document'
const styles = { bold: 'strong', italic: 'em', underline: 'u', strike: 's', code: 'code' } as const
const tags = {
  doc: 'div',
  paragraph: 'p',
  bulletList: 'ul',
  orderedList: 'ol',
  listItem: 'li',
  blockquote: 'blockquote',
  codeBlock: 'pre',
  hardBreak: 'br',
  horizontalRule: 'hr',
} as const
function renderNode(node: ForumNode): VNode {
  if (node.type === 'text') {
    let out = h('span', node.text)
    for (const mark of node.marks ?? []) {
      if (mark.type === 'link') {
        const href = forumLink(mark.attrs?.href)
        if (href)
          out = h('a', { href, rel: 'noreferrer noopener nofollow', class: 'text-primary underline' }, [out])
      } else out = h(styles[mark.type], [out])
    }
    return out
  }
  const tag =
    node.type === 'heading'
      ? node.attrs?.level === 1
        ? 'h2'
        : node.attrs?.level === 3
          ? 'h4'
          : 'h3'
      : tags[node.type]
  return h(tag, {}, node.content?.map(renderNode))
}
export default defineComponent({
  props: { node: { type: Object as PropType<ForumNode>, required: true } },
  setup(props) {
    return () =>
      h(
        'div',
        {
          class:
            'space-y-2 whitespace-pre-wrap [overflow-wrap:anywhere] [&_blockquote]:border-s-2 [&_blockquote]:ps-3 [&_blockquote]:text-muted-foreground [&_ul]:list-disc [&_ol]:list-decimal [&_li]:ms-6 [&_pre]:overflow-auto [&_h2]:font-bold [&_h3]:font-semibold [&_h4]:font-medium',
        },
        [renderNode(props.node)],
      )
  },
})
</script>
