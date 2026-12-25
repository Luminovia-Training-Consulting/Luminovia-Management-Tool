<script setup lang="ts">
import {
  draggable,
  dropTargetForElements,
  monitorForElements,
} from '@atlaskit/pragmatic-drag-and-drop/adapter/element-adapter'
import { computed, onBeforeUnmount, onMounted, ref, watch, type ComponentPublicInstance } from 'vue'
import { RouterLink } from 'vue-router'
import InfiniteSentinel from '~/components/atoms/InfiniteSentinel.vue'
import { featureAccent, type FeatureAccentTone } from '~/lib/feature-accents'
import { jobStatus } from '~/lib/jobs'
import { portalCardClass } from '~/lib/tones'
import { cn } from '~/lib/utils'
import type { Offer } from '~/lib/job-board'

type JobOfferDragData = {
  type: 'job-offer'
  offerId: string
  status: Offer['status']
}

function isJobOfferDragData(data: Record<string, unknown>): data is JobOfferDragData {
  return (
    data.type === 'job-offer' &&
    typeof data.offerId === 'string' &&
    (data.status === 'draft' ||
      data.status === 'published' ||
      data.status === 'filled' ||
      data.status === 'archived')
  )
}

const props = defineProps<{
  status: Offer['status']
  cards: Offer[]
  busy: boolean
  drag?: Offer
  lecturers?: ReadonlyMap<string, string[]>
  bulkMode?: boolean
  canBulkDelete?: boolean
  selectedIds?: ReadonlySet<string>
}>()
const emit = defineEmits<{
  move: [card: Offer, status: string]
  drag: [card?: Offer]
  drop: [target: Offer['status']]
  toggleSelect: [id: string]
  selectColumn: [status: Offer['status']]
  edit: [card: Offer]
  duplicate: [card: Offer]
  remove: [card: Offer]
}>()
const limit = ref(24)
const sectionRef = ref<HTMLElement | null>(null)
const isDraggedOver = ref(false)
const cardElements = new Map<string, HTMLElement>()
const dragHandles = new Map<string, HTMLElement>()
const registeredPairs = new Map<string, { element: HTMLElement; dragHandle: HTMLElement }>()
const cardCleanups = new Map<string, () => void>()
let dropCleanup: (() => void) | undefined
let monitorCleanup: (() => void) | undefined

const cardById = computed(() => {
  const map = new Map<string, Offer>()
  for (const card of props.cards) map.set(card.id, card)
  return map
})

const statusItems: Array<{ label: string; value: Offer['status'] }> = [
  { label: 'Entwurf', value: 'draft' },
  { label: 'Veröffentlicht', value: 'published' },
  { label: 'Archiviert', value: 'archived' },
]

const tones: Record<Offer['status'], FeatureAccentTone> = {
  draft: 'lilac',
  published: 'mint',
  filled: 'blue',
  archived: 'peach',
}
const accent = computed(() => featureAccent(tones[props.status] ?? 'blue'))
const target = computed(
  () => !!props.drag && props.drag.status !== props.status && props.status !== 'filled' && !props.busy,
)
function onStatusSelect(card: Offer, next: unknown) {
  if (typeof next !== 'string' || !next || next === card.status) return
  emit('move', card, next)
}
function mutable(row: Offer) {
  return row.status !== 'filled' && row.can_transition && row.confirmed_count === 0
}
function selectable(row: Offer) {
  return mutable(row) || Boolean(props.canBulkDelete && row.status !== 'filled' && row.confirmed_count === 0)
}
const hasSelectableCards = computed(() => props.cards.some(selectable))
function assignedNames(card: Offer): string[] {
  const mapped = props.lecturers?.get(card.id)
  if (mapped?.length) return mapped
  return card.assigned_lecturers.map((lecturer) => lecturer.name).filter(Boolean)
}

function unregisterCardDrag(id: string) {
  cardCleanups.get(id)?.()
  cardCleanups.delete(id)
  registeredPairs.delete(id)
}

function registerCardDrag(id: string) {
  const element = cardElements.get(id)
  const dragHandle = dragHandles.get(id)
  const card = cardById.value.get(id)
  if (!element || !dragHandle || !card || props.bulkMode || !mutable(card)) {
    unregisterCardDrag(id)
    return
  }
  const existing = registeredPairs.get(id)
  if (
    existing &&
    existing.element === element &&
    existing.dragHandle === dragHandle &&
    cardCleanups.has(id)
  ) {
    return
  }
  unregisterCardDrag(id)
  const cleanup = draggable({
    element,
    dragHandle,
    canDrag: () => {
      const latest = cardById.value.get(id)
      return Boolean(latest && !props.busy && !props.bulkMode && mutable(latest))
    },
    getInitialData: (): JobOfferDragData => ({
      type: 'job-offer',
      offerId: id,
      status: cardById.value.get(id)?.status ?? props.status,
    }),
  })
  cardCleanups.set(id, cleanup)
  registeredPairs.set(id, { element, dragHandle })
}

function setCardEl(id: string, el: Element | ComponentPublicInstance | null) {
  const htmlEl = el instanceof HTMLElement ? el : null
  if (!htmlEl) {
    unregisterCardDrag(id)
    cardElements.delete(id)
    return
  }
  if (cardElements.get(id) === htmlEl) return
  cardElements.set(id, htmlEl)
  registerCardDrag(id)
}

function setHandleEl(id: string, el: Element | ComponentPublicInstance | null) {
  const htmlEl = el instanceof HTMLElement ? el : null
  if (!htmlEl) {
    unregisterCardDrag(id)
    dragHandles.delete(id)
    return
  }
  if (dragHandles.get(id) === htmlEl) return
  dragHandles.set(id, htmlEl)
  registerCardDrag(id)
}

function setupDropTarget(el: HTMLElement | null) {
  dropCleanup?.()
  dropCleanup = undefined
  isDraggedOver.value = false
  if (!el) return
  dropCleanup = dropTargetForElements({
    element: el,
    canDrop: ({ source }) =>
      isJobOfferDragData(source.data) &&
      source.data.status !== props.status &&
      props.status !== 'filled' &&
      !props.busy &&
      !props.bulkMode,
    getData: () => ({ status: props.status }),
    onDragEnter: () => {
      isDraggedOver.value = true
    },
    onDragLeave: () => {
      isDraggedOver.value = false
    },
    onDrop: ({ source }) => {
      isDraggedOver.value = false
      if (!isJobOfferDragData(source.data)) return
      if (props.drag && props.drag.id === source.data.offerId) {
        emit('move', props.drag, props.status)
        return
      }
      emit('drop', props.status)
    },
  })
}

watch(sectionRef, (el) => setupDropTarget(el), { immediate: true })

watch(
  () => [props.cards, props.bulkMode, limit.value] as const,
  () => {
    const activeIds = new Set(props.cards.slice(0, limit.value).map((card) => card.id))
    for (const id of [...cardCleanups.keys()]) {
      const card = cardById.value.get(id)
      if (!activeIds.has(id) || props.bulkMode || !card || !mutable(card)) {
        unregisterCardDrag(id)
      }
    }
    for (const id of cardElements.keys()) {
      if (!activeIds.has(id)) cardElements.delete(id)
    }
    for (const id of dragHandles.keys()) {
      if (!activeIds.has(id)) dragHandles.delete(id)
    }
    if (!props.bulkMode) {
      for (const id of activeIds) {
        if (cardElements.has(id) && dragHandles.has(id)) registerCardDrag(id)
      }
    }
  },
)

onMounted(() => {
  monitorCleanup = monitorForElements({
    canMonitor: ({ source }) => isJobOfferDragData(source.data),
    onDragStart: ({ source }) => {
      if (!isJobOfferDragData(source.data) || source.data.status !== props.status) return
      const latest = cardById.value.get(source.data.offerId)
      if (latest) emit('drag', latest)
    },
    onDrop: ({ source }) => {
      isDraggedOver.value = false
      if (!isJobOfferDragData(source.data) || source.data.status !== props.status) return
      emit('drag')
    },
  })
})

onBeforeUnmount(() => {
  monitorCleanup?.()
  monitorCleanup = undefined
  dropCleanup?.()
  dropCleanup = undefined
  for (const cleanup of cardCleanups.values()) cleanup()
  cardCleanups.clear()
  registeredPairs.clear()
  cardElements.clear()
  dragHandles.clear()
})
</script>
<template>
  <section
    ref="sectionRef"
    :aria-label="jobStatus[status]"
    :class="
      cn(
        'flex min-w-0 flex-col rounded-2xl border border-t-4 border-hairline/80 bg-surface-muted/40 p-3 transition-colors xl:max-h-[calc(100dvh-16rem)]',
        accent.top,
        target && 'ring-2 ring-ring/50',
        isDraggedOver && 'bg-accented/20 ring-2 ring-ring',
      )
    "
  >
    <div class="mb-3 flex shrink-0 flex-wrap items-center justify-between gap-2">
      <h2 class="flex items-center gap-2 font-display font-bold tracking-tight">
        {{ jobStatus[status] }}
        <UBadge
          color="neutral"
          variant="soft"
          :label="cards.length"
          :class="cn('rounded-full px-2.5 py-0.5 text-xs font-semibold tabular-nums', accent.chip)"
        />
      </h2>
      <UButton
        v-if="bulkMode && hasSelectableCards"
        type="button"
        color="neutral"
        variant="ghost"
        size="xs"
        class="min-h-11 rounded-full px-2.5 text-xs font-medium lg:h-7 lg:min-h-7"
        label="Spalte wählen"
        :disabled="busy"
        @click="emit('selectColumn', status)"
      />
    </div>
    <div class="min-w-0 xl:min-h-0 xl:flex-1 xl:overflow-y-auto xl:pr-1">
      <ul class="space-y-3">
        <li v-for="card in cards.slice(0, limit)" :key="card.id" :ref="(el) => setCardEl(card.id, el)">
          <UCard
            :class="
              cn(
                portalCardClass(),
                'rounded-xl border-hairline/80 shadow-xs ring-0 transition-shadow duration-150 hover:shadow-md',
                bulkMode && selectedIds?.has(card.id) && 'border-primary/60 ring-2 ring-primary/30',
                drag?.id === card.id && 'opacity-60',
              )
            "
            :ui="{ body: 'space-y-3 p-3 sm:p-3 text-sm' }"
          >
            <div class="flex items-start gap-2">
              <UCheckbox
                v-if="bulkMode"
                :model-value="!!selectedIds?.has(card.id)"
                :disabled="busy || !selectable(card)"
                :label="card.title"
                :aria-label="
                  selectable(card) ? `Auftrag auswählen: ${card.title}` : `Auswahl gesperrt: ${card.title}`
                "
                class="min-h-8 min-w-0 flex-1 items-start"
                :ui="{ label: 'font-medium wrap-anywhere' }"
                @update:model-value="emit('toggleSelect', card.id)"
              />
              <template v-else>
                <span
                  v-if="mutable(card)"
                  :ref="(el) => setHandleEl(card.id, el)"
                  aria-hidden="true"
                  class="shrink-0 cursor-grab text-muted active:cursor-grabbing"
                >
                  <UIcon name="i-lucide-grip-vertical" class="size-5" aria-hidden="true" />
                </span>
                <UIcon
                  v-else
                  name="i-lucide-lock-keyhole"
                  class="mt-0.5 size-4 shrink-0 text-muted"
                  role="img"
                  aria-label="Status gesperrt"
                />
                <RouterLink
                  class="min-w-0 font-medium wrap-anywhere hover:underline"
                  :to="{ path: '/job-board', query: { job: card.id } }"
                  >{{ card.title }}</RouterLink
                >
              </template>
            </div>
            <p class="text-xs text-muted tabular-nums">
              {{ card.confirmed_count }} von {{ card.capacity }} Plätzen belegt
            </p>
            <p v-if="assignedNames(card).length" class="text-xs text-muted wrap-anywhere">
              Lehrkräfte: {{ assignedNames(card).join(', ') }}
            </p>
            <div v-if="!bulkMode" class="grid gap-2">
              <USelect
                v-if="mutable(card)"
                :model-value="card.status"
                :items="statusItems"
                value-key="value"
                label-key="label"
                :aria-label="'Status für ' + card.title"
                :disabled="busy"
                class="w-full"
                @update:model-value="onStatusSelect(card, $event)"
              />
              <div class="flex flex-wrap items-center gap-1.5">
                <UButton
                  v-if="card.status !== 'archived'"
                  type="button"
                  color="neutral"
                  variant="ghost"
                  size="xs"
                  icon="i-lucide-pencil"
                  class="min-h-11 rounded-full px-2 text-xs lg:h-7 lg:min-h-7"
                  label="Bearbeiten"
                  :disabled="busy"
                  :aria-label="`Auftrag bearbeiten: ${card.title}`"
                  @click="emit('edit', card)"
                />
                <UButton
                  type="button"
                  color="neutral"
                  variant="ghost"
                  size="xs"
                  icon="i-lucide-copy"
                  class="min-h-11 rounded-full px-2 text-xs lg:h-7 lg:min-h-7"
                  label="Duplizieren"
                  :disabled="busy"
                  :aria-label="`Auftrag duplizieren: ${card.title}`"
                  @click="emit('duplicate', card)"
                />
                <UButton
                  v-if="canBulkDelete"
                  type="button"
                  color="error"
                  variant="ghost"
                  size="xs"
                  icon="i-lucide-trash-2"
                  class="min-h-11 rounded-full px-2 text-xs lg:h-7 lg:min-h-7"
                  label="Löschen"
                  :disabled="busy"
                  :aria-label="`Auftrag endgültig löschen: ${card.title}`"
                  @click="emit('remove', card)"
                />
              </div>
            </div>
          </UCard>
        </li>
      </ul>
      <InfiniteSentinel v-if="cards.length > limit" @visible="limit += 24" />
      <p v-if="!cards.length" class="text-sm text-muted">Keine Aufträge</p>
    </div>
  </section>
</template>
