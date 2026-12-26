<script setup lang="ts">
import { computed } from 'vue'
import { getRecentErrorRequestId, normalizeRequestId } from '~/lib/request-correlation'

export type AsyncStateVariant =
  | 'default'
  | 'spinner'
  | 'rows'
  | 'card'
  | 'cards'
  | 'table'
  | 'grid'
  | 'kanban'
  | 'detail'
  | 'inline'

const states = {
  loading: ['Wird geladen', 'i-lucide-loader-circle'],
  empty: ['Keine Einträge', 'i-lucide-inbox'],
  denied: ['Kein Zugriff', 'i-lucide-shield-alert'],
  unavailable: ['Der Dienst ist nicht erreichbar', 'i-lucide-cloud-off'],
} as const

const defaultCounts: Record<AsyncStateVariant, number> = {
  default: 4,
  spinner: 1,
  rows: 4,
  card: 1,
  cards: 3,
  table: 5,
  grid: 6,
  kanban: 3,
  detail: 3,
  inline: 1,
}

const variantMinHeight: Record<AsyncStateVariant, string> = {
  default: 'min-h-56',
  spinner: 'min-h-32',
  rows: 'min-h-56',
  card: 'min-h-48',
  cards: 'min-h-48',
  table: 'min-h-64',
  grid: 'min-h-40',
  kanban: 'min-h-72',
  detail: 'min-h-64',
  inline: 'min-h-5',
}

const props = withDefaults(
  defineProps<{
    state: keyof typeof states
    title?: string
    icon?: string
    message?: string
    variant?: AsyncStateVariant
    count?: number
    requestId?: string
  }>(),
  { variant: 'rows' },
)
defineEmits<{ retry: [] }>()

const itemCount = computed(() => Math.max(1, Math.floor(props.count ?? defaultCounts[props.variant])))
const loadingLabel = computed(() => props.message || states.loading[0])
const emptyDescription = computed(() => props.message ?? (props.title ? undefined : states.empty[0]))
const refId = computed(() =>
  props.state === 'unavailable'
    ? (normalizeRequestId(props.requestId) ?? getRecentErrorRequestId())
    : props.state === 'denied'
      ? normalizeRequestId(props.requestId)
      : undefined,
)
const rootClass = computed(() =>
  props.state === 'loading' && props.variant === 'inline'
    ? 'inline-flex min-h-5 items-center'
    : `w-full min-w-0 ${variantMinHeight[props.variant]}`,
)
</script>
<template>
  <div
    :role="state === 'unavailable' ? 'alert' : 'status'"
    :aria-busy="state === 'loading' || undefined"
    :class="rootClass"
  >
    <Transition name="portal-fade" mode="out-in">
      <UEmpty
        v-if="state === 'empty'"
        key="empty"
        variant="naked"
        :icon="icon || states.empty[1]"
        :title="title"
        :description="emptyDescription"
        :class="['border-0 bg-transparent', variantMinHeight[variant]]"
      >
        <template v-if="$slots.actions" #actions>
          <slot name="actions" />
        </template>
      </UEmpty>
      <div
        v-else-if="state === 'loading' && variant !== 'spinner'"
        :key="`loading-${variant}`"
        :class="variant === 'inline' ? 'inline-flex min-h-5 items-center gap-2' : 'w-full min-w-0'"
      >
        <span class="sr-only">{{ loadingLabel }}</span>
        <USkeleton v-if="variant === 'inline'" class="h-4 w-24 rounded-md" />
        <div v-else-if="variant === 'rows' || variant === 'default'" class="grid gap-2.5">
          <div
            v-for="index in itemCount"
            :key="index"
            class="flex items-center gap-3 rounded-xl border border-hairline bg-default p-3.5"
          >
            <USkeleton class="size-9 shrink-0 rounded-lg" />
            <div class="min-w-0 flex-1 space-y-2">
              <USkeleton class="h-3.5 w-2/5 max-w-48" />
              <USkeleton class="h-3 w-3/5 max-w-72" />
            </div>
            <USkeleton class="h-6 w-16 shrink-0 rounded-full" />
          </div>
        </div>
        <div
          v-else-if="variant === 'card'"
          class="min-h-48 min-w-0 space-y-3 rounded-2xl border border-hairline bg-default p-5"
        >
          <USkeleton class="h-3 w-20" />
          <USkeleton class="h-5 w-3/4" />
          <USkeleton class="h-3.5 w-full" />
          <USkeleton class="h-3.5 w-2/3" />
          <div class="flex gap-2 pt-1">
            <USkeleton class="h-6 w-16 rounded-full" />
            <USkeleton class="h-6 w-20 rounded-full" />
          </div>
        </div>
        <div v-else-if="variant === 'cards'" class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
          <div
            v-for="index in itemCount"
            :key="index"
            class="min-w-0 space-y-3 rounded-2xl border border-hairline bg-default p-5"
          >
            <USkeleton class="h-3 w-20" />
            <USkeleton class="h-5 w-3/4" />
            <USkeleton class="h-3.5 w-full" />
            <USkeleton class="h-3.5 w-2/3" />
            <div class="flex gap-2 pt-1">
              <USkeleton class="h-6 w-16 rounded-full" />
              <USkeleton class="h-6 w-20 rounded-full" />
            </div>
          </div>
        </div>
        <div
          v-else-if="variant === 'table'"
          class="min-h-64 overflow-hidden rounded-2xl border border-hairline bg-default"
        >
          <div class="grid grid-cols-4 gap-3 border-b border-hairline bg-surface-muted/50 px-4 py-3">
            <USkeleton class="h-3 w-3/5" />
            <USkeleton class="h-3 w-2/5" />
            <USkeleton class="h-3 w-1/2" />
            <USkeleton class="h-3 w-2/5 justify-self-end" />
          </div>
          <div
            v-for="index in itemCount"
            :key="index"
            class="grid grid-cols-4 items-center gap-3 border-b border-hairline/70 px-4 py-3.5 last:border-b-0"
          >
            <USkeleton class="h-4 w-4/5" />
            <USkeleton class="h-3.5 w-3/5" />
            <USkeleton class="h-6 w-16 rounded-full" />
            <USkeleton class="h-4 w-1/2 justify-self-end" />
          </div>
        </div>
        <div v-else-if="variant === 'grid'" class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          <div
            v-for="index in itemCount"
            :key="index"
            class="min-w-0 space-y-2 rounded-2xl border border-hairline bg-default p-4"
          >
            <USkeleton class="h-3 w-24" />
            <USkeleton class="h-6 w-2/3" />
            <USkeleton class="h-3 w-1/2" />
          </div>
        </div>
        <div v-else-if="variant === 'kanban'" class="grid gap-4 md:grid-cols-3">
          <div
            v-for="column in itemCount"
            :key="column"
            class="min-w-0 space-y-3 rounded-2xl border border-hairline bg-surface-muted/35 p-3.5"
          >
            <div class="flex items-center justify-between gap-2">
              <USkeleton class="h-4 w-24" />
              <USkeleton class="h-5 w-7 rounded-full" />
            </div>
            <div
              v-for="card in 2"
              :key="card"
              class="space-y-2 rounded-xl border border-hairline bg-default p-3"
            >
              <USkeleton class="h-4 w-4/5" />
              <USkeleton class="h-3 w-1/2" />
            </div>
          </div>
        </div>
        <div v-else class="space-y-4 rounded-2xl border border-hairline bg-default p-5">
          <div class="space-y-2 border-b border-hairline/80 pb-4">
            <USkeleton class="h-6 w-2/5 max-w-64" />
            <USkeleton class="h-4 w-3/5 max-w-96" />
          </div>
          <div v-for="section in itemCount" :key="section" class="space-y-2">
            <USkeleton class="h-3 w-24" />
            <USkeleton class="h-4 w-full" />
            <USkeleton class="h-4 w-4/5" />
          </div>
        </div>
      </div>
      <div
        v-else
        :key="state"
        :class="[
          'flex flex-col items-center justify-center gap-3 p-6 text-center text-muted',
          variantMinHeight[variant],
        ]"
      >
        <UIcon
          :name="icon || states[state][1]"
          class="size-5 shrink-0"
          :class="{ 'motion-safe:animate-spin': state === 'loading' }"
          aria-hidden="true"
        />
        <p v-if="title" class="font-medium text-foreground">{{ title }}</p>
        <p>{{ message || states[state][0] }}</p>
        <p v-if="refId" class="font-mono text-xs text-muted tabular-nums">Ref: #{{ refId }}</p>
        <div
          v-if="state === 'unavailable' || (state === 'denied' && $slots.actions)"
          class="flex flex-wrap justify-center gap-2"
        >
          <UButton v-if="state === 'unavailable'" color="neutral" variant="outline" @click="$emit('retry')"
            >Erneut versuchen</UButton
          >
          <slot name="actions" />
        </div>
      </div>
    </Transition>
  </div>
</template>
