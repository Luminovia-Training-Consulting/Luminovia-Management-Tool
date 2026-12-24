<script setup lang="ts">
import { X } from 'lucide-vue-next'
import { onMounted, onUnmounted, ref } from 'vue'
import Button from '~/components/ui/Button.vue'
import Card from '~/components/ui/Card.vue'
import Sheet from '~/components/ui/Sheet.vue'

const props = withDefaults(
  defineProps<{
    open?: boolean
    title: string
    description?: string
    wide?: boolean
    closeLabel?: string
  }>(),
  { open: false, wide: false, closeLabel: 'Details schließen' },
)
const emit = defineEmits<{ 'update:open': [value: boolean] }>()

const query = typeof window === 'undefined' ? undefined : window.matchMedia('(min-width: 80rem)')
const isDesktop = ref(Boolean(query?.matches))
function resize() {
  isDesktop.value = Boolean(query?.matches)
}
onMounted(() => {
  resize()
  query?.addEventListener('change', resize)
})
onUnmounted(() => query?.removeEventListener('change', resize))
</script>

<template>
  <aside
    v-if="open && isDesktop"
    :aria-label="title"
    :class="['sticky top-20 max-w-full shrink-0 self-start', props.wide ? 'w-80 xl:w-[28rem]' : 'w-80']"
  >
    <Card
      accent="blue"
      class="flex max-h-[calc(100dvh-6.25rem)] flex-col overflow-hidden rounded-2xl p-0 shadow-sm"
    >
      <header
        class="flex items-start justify-between gap-3 border-b border-hairline surface-hero tone-blue p-5"
      >
        <div class="min-w-0">
          <h2 class="font-display text-lg font-semibold tracking-tight wrap-anywhere">{{ title }}</h2>
          <p v-if="description" class="mt-1 text-sm text-muted-foreground">{{ description }}</p>
        </div>
        <Button
          type="button"
          size="icon"
          variant="ghost"
          shape="pill"
          :aria-label="props.closeLabel"
          class="-mt-1.5 -mr-1.5 shrink-0"
          @click="emit('update:open', false)"
        >
          <X class="size-4" aria-hidden="true" />
        </Button>
      </header>
      <div class="min-h-0 space-y-5 overflow-y-auto p-5">
        <div v-if="$slots.metadata" class="flex flex-wrap gap-2 border-b border-hairline/80 pb-4">
          <slot name="metadata" />
        </div>
        <slot />
      </div>
      <footer v-if="$slots.footer" class="border-t border-hairline/80 bg-surface-muted/30 p-5">
        <slot name="footer" />
      </footer>
    </Card>
  </aside>
  <Sheet
    v-else-if="!isDesktop"
    :open="open"
    :title="title"
    :description="description"
    :close-label="props.closeLabel"
    @update:open="emit('update:open', $event)"
  >
    <div v-if="$slots.metadata" class="mb-5 flex flex-wrap gap-2 border-b border-hairline/80 pb-4">
      <slot name="metadata" />
    </div>
    <slot />
    <template v-if="$slots.footer" #footer><slot name="footer" /></template>
  </Sheet>
</template>
