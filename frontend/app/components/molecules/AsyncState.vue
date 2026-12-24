<script setup lang="ts">
import { computed } from 'vue'
import { LoaderCircle, ShieldAlert, Inbox, CloudOff } from 'lucide-vue-next'
import Button from '~/components/ui/Button.vue'
import EmptyState from '~/components/ui/EmptyState.vue'
import Skeleton from '~/components/ui/Skeleton.vue'

export type AsyncStateVariant =
  | 'spinner'
  | 'rows'
  | 'cards'
  | 'table'
  | 'grid'
  | 'kanban'
  | 'detail'
  | 'inline'

const states = {
  loading: ['Wird geladen', LoaderCircle],
  empty: ['Keine Einträge', Inbox],
  denied: ['Kein Zugriff', ShieldAlert],
  unavailable: ['Der Dienst ist nicht erreichbar', CloudOff],
} as const

const defaultCounts: Record<AsyncStateVariant, number> = {
  spinner: 1,
  rows: 4,
  cards: 3,
  table: 5,
  grid: 6,
  kanban: 3,
  detail: 3,
  inline: 1,
}

const props = withDefaults(
  defineProps<{
    state: keyof typeof states
    message?: string
    variant?: AsyncStateVariant
    count?: number
  }>(),
  { variant: 'spinner' },
)
defineEmits<{ retry: [] }>()

const itemCount = computed(() => Math.max(1, Math.floor(props.count ?? defaultCounts[props.variant])))
const loadingLabel = computed(() => props.message || states.loading[0])
</script>
<template>
  <EmptyState
    v-if="state === 'empty'"
    :icon="states.empty[1]"
    :message="message || states.empty[0]"
    class="border-0 bg-transparent"
  />
  <div
    v-else-if="state === 'loading' && variant !== 'spinner'"
    role="status"
    aria-busy="true"
    :class="variant === 'inline' ? 'inline-flex items-center gap-2' : 'w-full min-w-0'"
  >
    <span class="sr-only">{{ loadingLabel }}</span>
    <Skeleton v-if="variant === 'inline'" class="h-4 w-24 rounded-md" />
    <div v-else-if="variant === 'rows'" class="grid gap-2.5">
      <div
        v-for="index in itemCount"
        :key="index"
        class="flex items-center gap-3 rounded-xl border border-hairline bg-card p-3.5"
      >
        <Skeleton class="size-9 shrink-0 rounded-lg" />
        <div class="min-w-0 flex-1 space-y-2">
          <Skeleton class="h-3.5 w-2/5 max-w-48" />
          <Skeleton class="h-3 w-3/5 max-w-72" />
        </div>
        <Skeleton class="h-6 w-16 shrink-0 rounded-full" />
      </div>
    </div>
    <div v-else-if="variant === 'cards'" class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
      <div
        v-for="index in itemCount"
        :key="index"
        class="min-w-0 space-y-3 rounded-2xl border border-hairline bg-card p-5"
      >
        <Skeleton class="h-3 w-20" />
        <Skeleton class="h-5 w-3/4" />
        <Skeleton class="h-3.5 w-full" />
        <Skeleton class="h-3.5 w-2/3" />
        <div class="flex gap-2 pt-1">
          <Skeleton class="h-6 w-16 rounded-full" />
          <Skeleton class="h-6 w-20 rounded-full" />
        </div>
      </div>
    </div>
    <div v-else-if="variant === 'table'" class="overflow-hidden rounded-2xl border border-hairline bg-card">
      <div class="grid grid-cols-4 gap-3 border-b border-hairline bg-surface-muted/50 px-4 py-3">
        <Skeleton class="h-3 w-3/5" />
        <Skeleton class="h-3 w-2/5" />
        <Skeleton class="h-3 w-1/2" />
        <Skeleton class="h-3 w-2/5 justify-self-end" />
      </div>
      <div
        v-for="index in itemCount"
        :key="index"
        class="grid grid-cols-4 items-center gap-3 border-b border-hairline/70 px-4 py-3.5 last:border-b-0"
      >
        <Skeleton class="h-4 w-4/5" />
        <Skeleton class="h-3.5 w-3/5" />
        <Skeleton class="h-6 w-16 rounded-full" />
        <Skeleton class="h-4 w-1/2 justify-self-end" />
      </div>
    </div>
    <div v-else-if="variant === 'grid'" class="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
      <div
        v-for="index in itemCount"
        :key="index"
        class="min-w-0 space-y-2 rounded-2xl border border-hairline bg-card p-4"
      >
        <Skeleton class="h-3 w-24" />
        <Skeleton class="h-6 w-2/3" />
        <Skeleton class="h-3 w-1/2" />
      </div>
    </div>
    <div v-else-if="variant === 'kanban'" class="grid gap-4 md:grid-cols-3">
      <div
        v-for="column in itemCount"
        :key="column"
        class="min-w-0 space-y-3 rounded-2xl border border-hairline bg-surface-muted/35 p-3.5"
      >
        <div class="flex items-center justify-between gap-2">
          <Skeleton class="h-4 w-24" />
          <Skeleton class="h-5 w-7 rounded-full" />
        </div>
        <div v-for="card in 2" :key="card" class="space-y-2 rounded-xl border border-hairline bg-card p-3">
          <Skeleton class="h-4 w-4/5" />
          <Skeleton class="h-3 w-1/2" />
        </div>
      </div>
    </div>
    <div v-else class="space-y-4 rounded-2xl border border-hairline bg-card p-5">
      <div class="space-y-2 border-b border-hairline/80 pb-4">
        <Skeleton class="h-6 w-2/5 max-w-64" />
        <Skeleton class="h-4 w-3/5 max-w-96" />
      </div>
      <div v-for="section in itemCount" :key="section" class="space-y-2">
        <Skeleton class="h-3 w-24" />
        <Skeleton class="h-4 w-full" />
        <Skeleton class="h-4 w-4/5" />
      </div>
    </div>
  </div>
  <div
    v-else
    role="status"
    :aria-busy="state === 'loading' || undefined"
    class="flex flex-col items-center gap-3 p-6 text-center text-muted-foreground"
  >
    <component
      :is="states[state][1]"
      :class="{ 'motion-safe:animate-spin': state === 'loading' }"
      aria-hidden="true"
    />{{ message || states[state][0]
    }}<Button v-if="state === 'unavailable'" variant="outline" @click="$emit('retry')"
      >Erneut versuchen</Button
    >
  </div>
</template>
