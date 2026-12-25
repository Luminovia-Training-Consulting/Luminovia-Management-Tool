<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { portalCardClass } from '~/lib/tones'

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
  <Transition v-if="isDesktop" name="portal-inspector">
    <aside
      v-if="open"
      :aria-label="title"
      :class="['sticky top-20 max-w-full shrink-0 self-start', props.wide ? 'w-80 xl:w-[28rem]' : 'w-80']"
    >
      <UCard
        :class="portalCardClass({ accent: 'blue' })"
        class="flex max-h-[calc(100dvh-6.25rem)] flex-col overflow-hidden rounded-2xl shadow-sm"
        :ui="{
          header:
            'flex items-start justify-between gap-3 border-b border-hairline surface-hero tone-blue p-5',
          body: 'min-h-0 flex-1 space-y-5 overflow-y-auto p-5',
          footer: 'border-t border-hairline/80 bg-surface-muted/30 p-5',
        }"
      >
        <template #header>
          <div class="min-w-0">
            <h2 class="font-display text-lg font-semibold tracking-tight wrap-anywhere">{{ title }}</h2>
            <p v-if="description" class="mt-1 text-sm text-muted">{{ description }}</p>
          </div>
          <UButton
            type="button"
            icon="i-lucide-x"
            color="neutral"
            variant="ghost"
            square
            :aria-label="props.closeLabel"
            class="-mt-1.5 -mr-1.5 shrink-0 rounded-full"
            @click="emit('update:open', false)"
          />
        </template>
        <div v-if="$slots.metadata" class="flex flex-wrap gap-2 border-b border-hairline/80 pb-4">
          <slot name="metadata" />
        </div>
        <slot />
        <template v-if="$slots.footer" #footer><slot name="footer" /></template>
      </UCard>
    </aside>
  </Transition>
  <USlideover
    v-else
    :open="open"
    :title="title"
    :description="description"
    @update:open="emit('update:open', $event)"
  >
    <template #close="{ ui }">
      <UButton
        type="button"
        icon="i-lucide-x"
        color="neutral"
        variant="ghost"
        square
        :aria-label="props.closeLabel"
        :class="ui.close({ class: 'rounded-full' })"
      />
    </template>
    <template #body>
      <div v-if="$slots.metadata" class="mb-5 flex flex-wrap gap-2 border-b border-hairline/80 pb-4">
        <slot name="metadata" />
      </div>
      <slot />
    </template>
    <template v-if="$slots.footer" #footer><slot name="footer" /></template>
  </USlideover>
</template>
